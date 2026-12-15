//! The use cases: expand a message, search for a name, open an entity, page a relation.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Instant;

use wowbot_domain::{
    Candidate, DataVersion, EntityRef, EntityView, Found, Lookup, LookupExtractor, Matches,
    NameIndex, NameQuery, Relation, RelationPage, strip_code,
};

use crate::{Catalog, CatalogError, Cooldown, Names, Topic};

/// Most replies to one message. A search that posts nothing uses one up, so
/// one message cannot ask for endless searches.
const MAX_PER_MESSAGE: usize = 3;

/// A view with the data version for its footer.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewed {
    /// The view.
    pub view: EntityView,
    /// The data behind it.
    pub data: Option<DataVersion>,
}

/// Entities a name could mean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What to choose from, best first.
    pub candidates: Vec<Candidate>,
    /// How many matched in all.
    pub total: usize,
}

/// One thing to post.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// An entity's view.
    View(Box<Viewed>),
    /// "Did you mean…"
    Choice(Choice),
}

/// What to post for one message.
#[derive(Debug, Clone, PartialEq)]
pub struct Expansion {
    /// The replies, in order of appearance.
    pub replies: Vec<Reply>,
}

/// The bot's use cases over a catalog.
pub struct App<C> {
    catalog: C,
    extractors: Vec<Box<dyn LookupExtractor>>,
    cooldown: Mutex<Cooldown>,
    /// `None` until the first load.
    names: RwLock<Option<Arc<NameIndex>>>,
}

/// A reply before the data version is attached.
enum Resolved {
    View(EntityView),
    Choice(NameQuery, Choice),
}

impl Resolved {
    fn topic(&self) -> Topic {
        match self {
            Self::View(v) => Topic::Entity(v.entity()),
            Self::Choice(q, _) => Topic::Search(q.clone()),
        }
    }
}

impl<C: Catalog + Names> App<C> {
    /// `ExpandMessage`: what to post for `text` in `channel`, or `None`.
    ///
    /// # Errors
    /// [`CatalogError`] when the data version cannot be read. Failed
    /// lookups are logged and skipped.
    pub async fn expand(
        &self,
        text: &str,
        channel: u64,
        now: Instant,
    ) -> Result<Option<Expansion>, CatalogError> {
        let stripped = strip_code(text);
        let mut found: Vec<Found> = self
            .extractors
            .iter()
            .flat_map(|e| e.extract(&stripped))
            .collect();
        found.sort_by_key(|f| f.offset);

        let mut seen = HashSet::new();
        let mut shown: HashSet<EntityRef> = HashSet::new();
        let mut replies: Vec<Resolved> = Vec::new();
        let mut used = 0;
        for lookup in found.into_iter().map(|f| f.lookup) {
            if used == MAX_PER_MESSAGE {
                break;
            }
            if !seen.insert(lookup.clone()) {
                continue;
            }
            let searched = matches!(lookup, Lookup::Search(_));
            if let Lookup::Search(q) = &lookup
                && !self.allows(channel, &Topic::Search(q.clone()), now)
            {
                continue;
            }
            let matches = match &lookup {
                Lookup::Exact(e) => Matches::One(*e),
                Lookup::Search(q) => self.matches(q).await,
            };
            let reply = match (matches, lookup) {
                (Matches::One(e), _)
                    if !shown.contains(&e) && self.allows(channel, &Topic::Entity(e), now) =>
                {
                    self.try_view(e).await
                }
                (Matches::Choice { entities, total }, Lookup::Search(q)) => {
                    self.try_choice(q, &entities, total).await
                }
                _ => None,
            };
            if searched || reply.is_some() {
                used += 1;
            }
            if let Some(Resolved::View(v)) = &reply {
                shown.insert(v.entity());
            }
            replies.extend(reply);
        }
        if replies.is_empty() {
            return Ok(None);
        }
        {
            let mut cooldown = self.cooldown();
            for r in &replies {
                cooldown.record(channel, r.topic(), now);
            }
        }
        let data = self.catalog.data_version().await?;
        Ok(Some(Expansion {
            replies: replies
                .into_iter()
                .map(|r| match r {
                    Resolved::View(view) => Reply::View(Box::new(Viewed {
                        view,
                        data: data.clone(),
                    })),
                    Resolved::Choice(_, choice) => Reply::Choice(choice),
                })
                .collect(),
        }))
    }

    /// The best matches for `q`; nothing until names are loaded. Only the time
    /// and the number of matches are logged, never the text.
    async fn matches(&self, q: &NameQuery) -> Matches {
        let Some(index) = self.index() else {
            return Matches::Nothing;
        };
        let q = q.clone();
        let searched = tokio::task::spawn_blocking(move || {
            let start = Instant::now();
            (index.search(&q), start.elapsed())
        })
        .await;
        let (matches, elapsed) = match searched {
            Ok(done) => done,
            Err(e) => {
                tracing::warn!(error = %e, "name search stopped");
                return Matches::Nothing;
            }
        };
        let count = match &matches {
            Matches::Nothing => 0,
            Matches::One(_) => 1,
            Matches::Choice { total, .. } => *total,
        };
        tracing::info!(
            elapsed_us = elapsed.as_micros(),
            matches = count,
            "name search"
        );
        matches
    }

    async fn try_choice(
        &self,
        q: NameQuery,
        entities: &[EntityRef],
        total: usize,
    ) -> Option<Resolved> {
        let candidates = match self.catalog.candidates(entities).await {
            Ok(c) if c.is_empty() => return None,
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "could not read search matches");
                return None;
            }
        };
        let gone = entities.len().saturating_sub(candidates.len());
        let total = total.saturating_sub(gone);
        Some(Resolved::Choice(q, Choice { candidates, total }))
    }

    /// Reads every name again and returns how many are now searchable. An
    /// empty catalog returns 0 and keeps the names already held.
    ///
    /// # Errors
    /// [`CatalogError`] when the names cannot be read; the old ones stay.
    pub async fn reload_names(&self) -> Result<usize, CatalogError> {
        let names = self.catalog.names().await?;
        let index = tokio::task::spawn_blocking(move || NameIndex::new(names))
            .await
            .map_err(|e| CatalogError(Box::new(e)))?;
        let len = index.len();
        if len > 0 {
            *self.names.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(index));
        }
        Ok(len)
    }
}

impl<C> App<C> {
    fn index(&self) -> Option<Arc<NameIndex>> {
        self.names
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn cooldown(&self) -> MutexGuard<'_, Cooldown> {
        self.cooldown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn allows(&self, channel: u64, topic: &Topic, now: Instant) -> bool {
        self.cooldown().allows(channel, topic, now)
    }
}

impl<C: Catalog> App<C> {
    /// Builds the use cases with the triggers the bin chose.
    #[must_use]
    pub fn new(catalog: C, extractors: Vec<Box<dyn LookupExtractor>>) -> Self {
        Self {
            catalog,
            extractors,
            cooldown: Mutex::new(Cooldown::default()),
            names: RwLock::new(None),
        }
    }

    /// The catalog behind the use cases.
    #[must_use]
    pub const fn catalog(&self) -> &C {
        &self.catalog
    }

    /// The entity's view; failures are logged and give `None`.
    async fn try_view(&self, entity: EntityRef) -> Option<Resolved> {
        match self.view(entity).await {
            Ok(view) => view.map(Resolved::View),
            Err(e) => {
                tracing::warn!(error = %e, %entity, "lookup failed");
                None
            }
        }
    }

    async fn view(&self, entity: EntityRef) -> Result<Option<EntityView>, CatalogError> {
        Ok(match entity {
            EntityRef::Item(id) => self.catalog.item_view(id).await?.map(EntityView::Item),
            EntityRef::Quest(id) => self.catalog.quest_view(id).await?.map(EntityView::Quest),
            EntityRef::Npc(id) => self.catalog.npc_view(id).await?.map(EntityView::Npc),
            EntityRef::Object(id) => self.catalog.object_view(id).await?.map(EntityView::Object),
        })
    }

    /// `OpenEntity`: an entity's view with its data version.
    ///
    /// # Errors
    /// [`CatalogError`] when the catalog cannot answer.
    pub async fn open(&self, entity: EntityRef) -> Result<Option<Viewed>, CatalogError> {
        let Some(view) = self.view(entity).await? else {
            return Ok(None);
        };
        let data = self.catalog.data_version().await?;
        Ok(Some(Viewed { view, data }))
    }

    /// `PageRelation`: one page of a relation with the data version.
    ///
    /// # Errors
    /// [`CatalogError`] when the catalog cannot answer.
    pub async fn page(
        &self,
        rel: Relation,
        page: u16,
    ) -> Result<Option<(RelationPage, Option<DataVersion>)>, CatalogError> {
        let Some(p) = self.catalog.relation_page(rel, page).await? else {
            return Ok(None);
        };
        let data = self.catalog.data_version().await?;
        Ok(Some((p, data)))
    }

    /// Readiness: whether the catalog answers.
    pub async fn ping(&self) -> bool {
        self.catalog.data_version().await.is_ok()
    }
}

#[cfg(test)]
#[allow(
    clippy::unused_async_trait_impl,
    reason = "fakes read better as async fn"
)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use wowbot_domain::{
        BracketNameExtractor, Candidate, DataVersion, EntityRef, Found, Item, ItemId, ItemView,
        Lookup, LookupExtractor, NpcId, NpcView, ObjectId, ObjectView, QuestId, QuestView,
        Relation, RelationPage,
    };

    use crate::{Catalog, CatalogError, Names};

    type Named = Vec<(EntityRef, String)>;

    #[derive(Default)]
    struct FakeCatalog {
        calls: AtomicUsize,
        /// What the next loads give (`None` fails); then the usual names.
        loads: Mutex<VecDeque<Option<Named>>>,
        /// Entities gone since the names were loaded.
        gone: Vec<EntityRef>,
    }

    const fn item(id: u32) -> EntityRef {
        EntityRef::Item(ItemId::new(id))
    }

    fn usual_names() -> Named {
        [
            (1, "Cruel Barb"),
            (2, "Twin Blade"),
            (3, "Twin Blade"),
            (50, "Ghost Axe"),
        ]
        .map(|(id, n)| (item(id), n.to_owned()))
        .into()
    }

    impl Names for FakeCatalog {
        async fn names(&self) -> Result<Vec<(EntityRef, String)>, CatalogError> {
            let next = self.loads.lock().unwrap().pop_front();
            next.unwrap_or_else(|| Some(usual_names()))
                .ok_or_else(|| CatalogError(Box::new(Boom)))
        }
        async fn candidates(&self, wanted: &[EntityRef]) -> Result<Vec<Candidate>, CatalogError> {
            Ok(wanted
                .iter()
                .filter(|e| !self.gone.contains(e))
                .map(|&entity| Candidate {
                    entity,
                    name: "Twin Blade".into(),
                    quality: None,
                    item_level: None,
                    level_min: None,
                    level_max: None,
                    zone: None,
                })
                .collect())
        }
    }

    #[derive(Debug, thiserror::Error)]
    #[error("boom")]
    struct Boom;

    impl Catalog for FakeCatalog {
        async fn item_view(&self, id: ItemId) -> Result<Option<ItemView>, CatalogError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match id.get() {
                99 => Err(CatalogError(Box::new(Boom))),
                1..=10 => Ok(Some(ItemView {
                    item: Item::bare(id),
                    removed: false,
                    relations: vec![],
                })),
                _ => Ok(None),
            }
        }
        async fn quest_view(&self, _: QuestId) -> Result<Option<QuestView>, CatalogError> {
            Ok(None)
        }
        async fn npc_view(&self, _: NpcId) -> Result<Option<NpcView>, CatalogError> {
            Ok(None)
        }
        async fn object_view(&self, _: ObjectId) -> Result<Option<ObjectView>, CatalogError> {
            Ok(None)
        }
        async fn relation_page(
            &self,
            _: Relation,
            _: u16,
        ) -> Result<Option<RelationPage>, CatalogError> {
            Ok(None)
        }
        async fn data_version(&self) -> Result<Option<DataVersion>, CatalogError> {
            Ok(Some(DataVersion {
                forever_db: "2026.12.1".into(),
                client_build: "1.60.1.71346".into(),
            }))
        }
    }

    /// `<prefix><n>` becomes `item:n` at its offset.
    struct Prefixed(char);

    impl LookupExtractor for Prefixed {
        fn extract(&self, text: &str) -> Vec<Found> {
            text.match_indices(self.0)
                .filter_map(|(at, _)| {
                    let digits: String = text[at + 1..]
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    let id = digits.parse().ok()?;
                    Some(Found {
                        offset: at,
                        lookup: Lookup::Exact(EntityRef::Item(ItemId::new(id))),
                    })
                })
                .collect()
        }
    }

    fn app() -> App<FakeCatalog> {
        App::new(FakeCatalog::default(), extractors())
    }

    fn extractors() -> Vec<Box<dyn LookupExtractor>> {
        vec![
            Box::new(Prefixed('#')),
            Box::new(Prefixed('!')),
            Box::new(BracketNameExtractor),
        ]
    }

    async fn loaded(catalog: FakeCatalog) -> App<FakeCatalog> {
        let a = App::new(catalog, extractors());
        assert_eq!(a.reload_names().await.unwrap(), 4);
        a
    }

    /// `view 1` or `choice 2,3 of 2` for each reply.
    async fn said(a: &App<FakeCatalog>, text: &str, channel: u64, now: Instant) -> Vec<String> {
        let Some(x) = a.expand(text, channel, now).await.unwrap() else {
            return vec![];
        };
        x.replies
            .iter()
            .map(|r| match r {
                Reply::View(v) => format!("view {}", v.view.entity().id()),
                Reply::Choice(c) => {
                    let ids: Vec<String> = c
                        .candidates
                        .iter()
                        .map(|c| c.entity.id().to_string())
                        .collect();
                    format!("choice {} of {}", ids.join(","), c.total)
                }
            })
            .collect()
    }

    fn t0() -> Instant {
        Instant::now()
    }

    fn ids(x: &Expansion) -> Vec<u32> {
        x.replies
            .iter()
            .map(|r| match r {
                Reply::View(v) => v.view.entity().id(),
                Reply::Choice(c) => panic!("unexpected {c:?}"),
            })
            .collect()
    }

    #[tokio::test]
    async fn merges_extractors_in_order_of_appearance() {
        let x = app()
            .expand("!3 then #1 then !2", 1, t0())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ids(&x), [3, 1, 2]);
    }

    #[tokio::test]
    async fn dedupes_across_extractors_and_caps_at_three() {
        let x = app()
            .expand("#1 !1 #2 #3 #4", 1, t0())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ids(&x), [1, 2, 3]);
    }

    #[tokio::test]
    async fn misses_and_errors_are_skipped_and_do_not_use_the_cap() {
        let x = app()
            .expand("#50 #99 #1 #2 #3", 1, t0())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ids(&x), [1, 2, 3]);
    }

    #[tokio::test]
    async fn nothing_found_is_none() {
        assert!(app().expand("hello #50", 1, t0()).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn code_is_stripped_before_extractors_run() {
        assert!(
            app()
                .expand("`#1` ```!2```", 1, t0())
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn cooldown_is_per_channel_and_expires_after_30s() {
        let a = app();
        let t = t0();
        assert!(a.expand("#1", 1, t).await.unwrap().is_some());
        assert!(
            a.expand("#1", 1, t + Duration::from_secs(29))
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            a.expand("#1", 2, t + Duration::from_secs(29))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            a.expand("#1", 1, t + Duration::from_secs(31))
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn a_cooled_down_link_does_not_block_a_fresh_one() {
        let a = app();
        let t = t0();
        a.expand("#1", 1, t).await.unwrap();
        let x = a.expand("#1 #2", 1, t).await.unwrap().unwrap();
        assert_eq!(ids(&x), [2]);
    }

    #[tokio::test]
    async fn a_miss_does_not_start_a_cooldown() {
        let a = app();
        let t = t0();
        a.expand("#50", 1, t).await.unwrap();
        a.expand("#50", 1, t).await.unwrap();
        assert_eq!(a.catalog().calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn open_attaches_the_data_version() {
        let v = app()
            .open(EntityRef::Item(ItemId::new(1)))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(v.data.unwrap().forever_db, "2026.12.1");
        assert!(
            app()
                .open(EntityRef::Item(ItemId::new(50)))
                .await
                .unwrap()
                .is_none()
        );
    }

    const NONE: [&str; 0] = [];

    #[tokio::test]
    async fn names_give_views_choices_or_nothing() {
        for (text, want) in [
            ("got [[crual barb]] today", &["view 1"][..]),
            ("[[twin blade]]", &["choice 2,3 of 2"]),
            ("[[twin blade]] #1", &["choice 2,3 of 2", "view 1"]),
            ("#1 [[cruel barb]]", &["view 1"]),
            ("[[cruel barb]] #1", &["view 1"]),
            ("[[cruel barb]] [[cruel bsrb]]", &["view 1"]),
            ("[[ghost axe]]", &[]),
            ("`[[cruel barb]]`", &[]),
        ] {
            let a = loaded(FakeCatalog::default()).await;
            assert_eq!(said(&a, text, 1, t0()).await, want, "{text}");
        }
    }

    #[tokio::test]
    async fn searches_that_find_nothing_use_the_limit() {
        let a = loaded(FakeCatalog::default()).await;
        let t = t0();
        assert_eq!(said(&a, "[[zzzz]] [[yyyy]] [[xxxx]] #1", 1, t).await, NONE);
        assert_eq!(said(&a, "#50 #51 #52 #1", 1, t).await, ["view 1"]);
    }

    #[tokio::test]
    async fn a_link_and_a_name_share_the_cooldown() {
        let a = loaded(FakeCatalog::default()).await;
        let t = t0();
        let at = |s| t + Duration::from_secs(s);
        assert_eq!(said(&a, "#1", 1, t).await, ["view 1"]);
        assert_eq!(said(&a, "[[cruel barb]]", 1, at(29)).await, NONE);
        assert_eq!(said(&a, "[[cruel barb]]", 1, at(31)).await, ["view 1"]);
        assert_eq!(said(&a, "#1", 1, at(32)).await, NONE);
    }

    #[tokio::test]
    async fn a_choice_has_its_own_cooldown() {
        let a = loaded(FakeCatalog::default()).await;
        let t = t0();
        let later = t + Duration::from_secs(29);
        let choice = ["choice 2,3 of 2"];
        assert_eq!(said(&a, "[[twin blade]]", 1, t).await, choice);
        assert_eq!(said(&a, "[[Twin  Blade]]", 1, later).await, NONE);
        assert_eq!(said(&a, "[[Twin  Blade]]", 2, later).await, choice);
        assert_eq!(said(&a, "#2", 1, later).await, ["view 2"]);
    }

    #[tokio::test]
    async fn names_not_loaded_means_quiet_and_links_still_work() {
        assert_eq!(said(&app(), "[[cruel barb]] #2", 1, t0()).await, ["view 2"]);
    }

    #[tokio::test]
    async fn a_failed_or_empty_reload_keeps_the_old_names() {
        let a = loaded(FakeCatalog::default()).await;
        a.catalog.loads.lock().unwrap().extend([None, Some(vec![])]);
        assert!(a.reload_names().await.is_err());
        assert_eq!(said(&a, "[[cruel barb]]", 1, t0()).await, ["view 1"]);
        assert_eq!(a.reload_names().await.unwrap(), 0);
        assert_eq!(said(&a, "[[cruel barb]]", 2, t0()).await, ["view 1"]);
    }

    #[tokio::test]
    async fn entities_gone_since_the_load_are_dropped() {
        for (gone, want) in [
            (vec![item(2)], &["choice 3 of 1"][..]),
            (vec![item(2), item(3)], &[]),
        ] {
            let a = loaded(FakeCatalog {
                gone,
                ..FakeCatalog::default()
            })
            .await;
            assert_eq!(said(&a, "[[twin blade]]", 1, t0()).await, want);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reloads_every_ten_minutes_and_retries_after_one() {
        let catalog = FakeCatalog::default();
        catalog.loads.lock().unwrap().extend([
            None,
            Some(vec![]),
            Some(usual_names()),
            Some(usual_names()),
        ]);
        let a = Arc::new(App::new(catalog, extractors()));
        tokio::spawn(crate::keep_names_fresh(Arc::clone(&a)));
        let left = || a.catalog.loads.lock().unwrap().len();
        // Loads at 0 s (fails), 60 s (empty), 120 s (works), then 720 s.
        let mut now = 0;
        for (at, want) in [
            (1, 3),
            (59, 3),
            (61, 2),
            (119, 2),
            (121, 1),
            (719, 1),
            (721, 0),
        ] {
            tokio::time::sleep(Duration::from_secs(at - now)).await;
            now = at;
            assert_eq!(left(), want, "at {at} s");
        }
    }

    #[tokio::test]
    async fn ping_reports_catalog_health() {
        assert!(app().ping().await);
    }
}
