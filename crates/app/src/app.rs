//! The use cases: expand a message, resolve a lookup, open an entity, page a relation.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use wowbot_domain::{
    DataVersion, EntityRef, EntityView, Found, Lookup, LookupExtractor, Relation, RelationPage,
    strip_code,
};

use crate::{Catalog, CatalogError, Cooldown};

/// Most entities expanded from one message.
const MAX_PER_MESSAGE: usize = 3;

/// A view with the data version for its footer.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewed {
    /// The view.
    pub view: EntityView,
    /// The data behind it.
    pub data: Option<DataVersion>,
}

/// What to post for one message.
#[derive(Debug, Clone, PartialEq)]
pub struct Expansion {
    /// One view per entity, in order of appearance.
    pub views: Vec<Viewed>,
}

/// The bot's use cases over a catalog.
pub struct App<C> {
    catalog: C,
    extractors: Vec<Box<dyn LookupExtractor>>,
    cooldown: Mutex<Cooldown>,
}

const fn entity_of(lookup: &Lookup) -> Option<EntityRef> {
    match lookup {
        Lookup::Exact(e) => Some(*e),
        Lookup::Search(_) => None,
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
        }
    }

    /// The catalog behind the use cases.
    #[must_use]
    pub const fn catalog(&self) -> &C {
        &self.catalog
    }

    /// `ExpandMessage`: the views to post for `text` in `channel`, or `None`.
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
        let lookups: Vec<Lookup> = {
            let cooldown = self.cooldown.lock().unwrap_or_else(PoisonError::into_inner);
            found
                .into_iter()
                .map(|f| f.lookup)
                .filter(|l| seen.insert(l.clone()))
                .filter(|l| entity_of(l).is_some_and(|e| cooldown.allows(channel, e, now)))
                .collect()
        };
        let mut views = Vec::new();
        for lookup in lookups {
            if views.len() == MAX_PER_MESSAGE {
                break;
            }
            match self.resolve(&lookup).await {
                Ok(Some(view)) => views.push(view),
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, lookup = ?entity_of(&lookup), "lookup failed"),
            }
        }
        if views.is_empty() {
            return Ok(None);
        }
        {
            let mut cooldown = self.cooldown.lock().unwrap_or_else(PoisonError::into_inner);
            for v in &views {
                cooldown.record(channel, v.entity(), now);
            }
        }
        let data = self.catalog.data_version().await?;
        Ok(Some(Expansion {
            views: views
                .into_iter()
                .map(|view| Viewed {
                    view,
                    data: data.clone(),
                })
                .collect(),
        }))
    }

    /// `ResolveLookup`: one lookup to its view.
    ///
    /// # Errors
    /// [`CatalogError`] when the catalog cannot answer.
    pub async fn resolve(&self, lookup: &Lookup) -> Result<Option<EntityView>, CatalogError> {
        match *lookup {
            Lookup::Exact(entity) => self.view(entity).await,
            Lookup::Search(_) => Ok(None),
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use wowbot_domain::{
        DataVersion, EntityRef, Found, Item, ItemId, ItemView, Lookup, LookupExtractor, NpcId,
        NpcView, ObjectId, ObjectView, QuestId, QuestView, Relation, RelationPage,
    };

    use crate::{Catalog, CatalogError};

    #[derive(Default)]
    struct FakeCatalog {
        calls: AtomicUsize,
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
        App::new(
            FakeCatalog::default(),
            vec![Box::new(Prefixed('#')), Box::new(Prefixed('!'))],
        )
    }

    fn t0() -> Instant {
        Instant::now()
    }

    fn ids(x: &Expansion) -> Vec<u32> {
        x.views.iter().map(|v| v.view.entity().id()).collect()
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

    #[tokio::test]
    async fn resolve_goes_to_the_catalog() {
        let a = app();
        assert!(
            a.resolve(&Lookup::Exact(EntityRef::Item(ItemId::new(2))))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            a.resolve(&Lookup::Exact(EntityRef::Item(ItemId::new(99))))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn ping_reports_catalog_health() {
        assert!(app().ping().await);
    }
}
