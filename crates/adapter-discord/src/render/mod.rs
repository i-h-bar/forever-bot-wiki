//! Components V2 messages for views, relation lists and notices.

mod header;

use crate::coins::CoinEmojis;
use twilight_model::channel::message::Component;
use twilight_model::channel::message::component::{
    ActionRow, Button, ButtonStyle, Container, Section, SelectMenu, SelectMenuOption,
    SelectMenuType, Separator, TextDisplay, Thumbnail, UnfurledMediaItem,
};
use twilight_model::id::Id;
use twilight_model::id::marker::UserMarker;
use wowbot_app::{Choice, Viewed};
use wowbot_domain::text::{candidate_detail, entry_detail, entry_label, quality_colour};
use wowbot_domain::{
    Candidate, DataVersion, EntityKind, EntityRef, EntityView, RelationEntry, RelationPage,
    wowhead_url,
};

use crate::budget::{TextBudget, text_len, truncate_chars};
use crate::custom_id::{ComponentId, OptionValue};
use header::{Header, display_name, esc};

/// Whether a view is posted for everyone or shown to one user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A reply in the channel: selects, no share button.
    Public,
    /// Only the clicking user sees it: adds the share button.
    Ephemeral,
}

/// Most text the header may use, so relation sections keep room.
const HEADER_CAP: usize = 2600;
/// Entries listed per relation section in a view.
const SECTION_LINES: usize = 5;
/// Options a select may hold.
const MAX_OPTIONS: usize = 25;
/// Discord's limit for option labels and descriptions.
const OPTION_TEXT: usize = 100;

const QUEST_COLOUR: u32 = 0xff_d100;
const NPC_COLOUR: u32 = 0x4f_c3f7;
const OBJECT_COLOUR: u32 = 0x8d_6e63;

const fn text(content: String) -> Component {
    Component::TextDisplay(TextDisplay { content, id: None })
}

const fn separator() -> Component {
    Component::Separator(Separator {
        divider: Some(true),
        id: None,
        spacing: None,
    })
}

const fn container(accent: u32, components: Vec<Component>) -> Component {
    Component::Container(Container {
        accent_color: Some(Some(accent)),
        components,
        id: None,
        spoiler: None,
    })
}

const fn row(components: Vec<Component>) -> Component {
    Component::ActionRow(ActionRow {
        components,
        id: None,
    })
}

fn button(id: ComponentId, label: &str, disabled: bool) -> Component {
    Component::Button(Button {
        custom_id: Some(id.encode()),
        disabled,
        emoji: None,
        id: None,
        label: Some(label.to_owned()),
        sku_id: None,
        style: ButtonStyle::Secondary,
        url: None,
    })
}

const fn kind_colour(kind: EntityKind) -> u32 {
    match kind {
        EntityKind::Item => quality_colour(None),
        EntityKind::Quest => QUEST_COLOUR,
        EntityKind::Npc => NPC_COLOUR,
        EntityKind::Object => OBJECT_COLOUR,
    }
}

const fn accent(view: &EntityView) -> u32 {
    match view {
        EntityView::Item(v) => quality_colour(v.item.quality),
        other => kind_colour(other.entity().kind()),
    }
}

fn footer(entity: EntityRef, data: Option<&DataVersion>) -> String {
    let link = format!("-# [Wowhead](<{}>)", wowhead_url(entity));
    data.map_or_else(
        || link.clone(),
        |d| {
            format!(
                "{link} · Data: forever-db {} + pfQuest · client {}",
                esc(&d.forever_db, 40),
                esc(&d.client_build, 40)
            )
        },
    )
}

fn entry_line(e: &RelationEntry) -> String {
    let label = esc(&entry_label(e), OPTION_TEXT);
    let detail = entry_detail(e);
    if detail.is_empty() {
        label
    } else {
        format!("{label} — {}", esc(&detail, OPTION_TEXT))
    }
}

/// The header text, cut by whole lines to fit `cap` (title and trailer always kept).
fn fit_header(h: &Header, budget: &mut TextBudget) -> String {
    let cap = budget.remaining().min(HEADER_CAP);
    let trailer_len = h.trailer.as_deref().map_or(0, |t| text_len(t) + 1);
    let mut out = h.title.clone();
    let mut used = text_len(&out) + trailer_len;
    for line in &h.lines {
        let len = text_len(line) + 1;
        if used + len > cap {
            if used + 2 <= cap {
                out.push_str("\n…");
            }
            break;
        }
        out.push('\n');
        out.push_str(line);
        used += len;
    }
    if let Some(t) = &h.trailer {
        out.push('\n');
        out.push_str(t);
    }
    budget
        .take(out)
        .unwrap_or_else(|| truncate_chars(&h.title, 50))
}

/// A relation's section: its title, up to five entries and `…and N more`,
/// shrunk until it fits the budget; `None` when even the title does not fit.
fn section(p: &RelationPage, heading: Option<&str>, budget: &mut TextBudget) -> Option<String> {
    let lines: Vec<String> = p
        .entries
        .iter()
        .take(SECTION_LINES)
        .map(entry_line)
        .collect();
    for shown in (0..=lines.len()).rev() {
        let mut s = String::new();
        if let Some(h) = heading {
            s.push_str(h);
            s.push('\n');
        }
        s.push_str("**");
        s.push_str(p.relation.kind.title());
        s.push_str("**");
        for l in lines.iter().take(shown) {
            s.push('\n');
            s.push_str(l);
        }
        let more = u64::from(p.total).saturating_sub(shown as u64);
        if more > 0 {
            s.push_str("\n…and ");
            s.push_str(&more.to_string());
            s.push_str(" more");
        }
        if let Some(s) = budget.take(s) {
            return Some(s);
        }
    }
    None
}

fn option(e: &RelationEntry) -> SelectMenuOption {
    let detail = entry_detail(e);
    SelectMenuOption {
        default: false,
        description: (!detail.is_empty()).then(|| truncate_chars(&detail, OPTION_TEXT)),
        emoji: None,
        label: truncate_chars(&entry_label(e), OPTION_TEXT),
        value: OptionValue::Entity(e.entity).encode(),
    }
}

/// A select of the page's entries; past 25 in total, the 25th option is `More…`.
fn select(p: &RelationPage, with_more: bool) -> Option<Component> {
    let more = with_more && usize::try_from(p.total).unwrap_or(usize::MAX) > MAX_OPTIONS;
    let room = if more { MAX_OPTIONS - 1 } else { MAX_OPTIONS };
    let mut options: Vec<SelectMenuOption> = Vec::new();
    for e in &p.entries {
        if options.len() == room {
            break;
        }
        let o = option(e);
        if !options.iter().any(|x| x.value == o.value) {
            options.push(o);
        }
    }
    if options.is_empty() {
        return None;
    }
    if more {
        options.push(SelectMenuOption {
            default: false,
            description: None,
            emoji: None,
            label: "More…".to_owned(),
            value: OptionValue::More.encode(),
        });
    }
    Some(menu(
        ComponentId::Relation {
            relation: p.relation,
            page: p.page,
        },
        &format!("{}…", p.relation.kind.title()),
        options,
    ))
}

/// A row holding one select.
fn menu(id: ComponentId, placeholder: &str, options: Vec<SelectMenuOption>) -> Component {
    row(vec![Component::SelectMenu(SelectMenu {
        channel_types: None,
        custom_id: id.encode(),
        default_values: None,
        disabled: false,
        id: None,
        kind: SelectMenuType::Text,
        max_values: None,
        min_values: None,
        options: Some(options),
        placeholder: Some(truncate_chars(placeholder, OPTION_TEXT)),
        required: None,
    })])
}

/// One candidate as an option. `twins` adds its ID, kept whole, because
/// another option reads the same.
fn candidate_option(c: &Candidate, twins: bool) -> SelectMenuOption {
    let detail = candidate_detail(c);
    let id = format!("#{}", c.entity.id());
    let description = match (detail.is_empty(), twins) {
        (true, false) => None,
        (true, true) => Some(id),
        (false, false) => Some(truncate_chars(&detail, OPTION_TEXT)),
        (false, true) => {
            let id = format!(" · {id}");
            let room = OPTION_TEXT.saturating_sub(id.chars().count());
            Some(truncate_chars(&detail, room) + &id)
        }
    };
    SelectMenuOption {
        default: false,
        description,
        emoji: None,
        label: truncate_chars(&c.name, OPTION_TEXT),
        value: OptionValue::Entity(c.entity).encode(),
    }
}

/// "Did you mean…", with a select of the entities a name could be.
#[must_use]
pub fn render_choice(c: &Choice) -> Vec<Component> {
    let shown: Vec<&Candidate> = c.candidates.iter().take(MAX_OPTIONS).collect();
    let reads = |c: &Candidate| {
        (
            truncate_chars(&c.name, OPTION_TEXT),
            truncate_chars(&candidate_detail(c), OPTION_TEXT),
        )
    };
    let options = shown
        .iter()
        .map(|c| {
            let twins = shown.iter().filter(|o| reads(o) == reads(c)).count() > 1;
            candidate_option(c, twins)
        })
        .collect();
    let mut heading = "Did you mean…".to_owned();
    if c.total > shown.len() {
        heading.push_str("\nShowing ");
        heading.push_str(&shown.len().to_string());
        heading.push_str(" of ");
        heading.push_str(&c.total.to_string());
    }
    let colour = shown.first().map_or(EntityKind::Item, |c| c.entity.kind());
    vec![container(
        kind_colour(colour),
        vec![text(heading), menu(ComponentId::Pick, "Pick one…", options)],
    )]
}

fn render(
    v: &Viewed,
    mode: Mode,
    shared_by: Option<String>,
    coins: Option<&CoinEmojis>,
) -> Vec<Component> {
    let mut budget = TextBudget::new(TextBudget::MESSAGE);
    let entity = v.view.entity();
    let shared = shared_by.and_then(|s| budget.take(s));
    let foot = budget.take(footer(entity, v.data.as_ref()));
    let h = header::build(&v.view, coins);
    let head = text(fit_header(&h, &mut budget));

    let mut inner = vec![match &h.icon {
        Some(url) => Component::Section(Section {
            accessory: Box::new(Component::Thumbnail(Thumbnail {
                description: None,
                id: None,
                media: UnfurledMediaItem {
                    content_type: None,
                    height: None,
                    proxy_url: None,
                    url: url.clone(),
                    width: None,
                },
                spoiler: None,
            })),
            components: vec![head],
            id: None,
        }),
        None => head,
    }];

    let relations: Vec<&RelationPage> = v.view.relations().iter().filter(|p| p.total > 0).collect();
    let mut sections = Vec::new();
    for p in &relations {
        let heading =
            (sections.is_empty() && entity.kind() == EntityKind::Item).then_some("Known sources");
        if let Some(s) = section(p, heading, &mut budget) {
            sections.push(text(s));
        }
    }
    if !sections.is_empty() {
        inner.push(separator());
        inner.extend(sections);
    }
    let selects: Vec<Component> = relations.iter().filter_map(|p| select(p, true)).collect();
    if !selects.is_empty() {
        inner.push(separator());
        inner.extend(selects);
    }
    if mode == Mode::Ephemeral {
        inner.push(row(vec![button(
            ComponentId::Share(entity),
            "Share to channel",
            false,
        )]));
    }
    inner.extend(foot.map(text));

    let mut out = Vec::new();
    out.extend(shared.map(text));
    out.push(container(accent(&v.view), inner));
    out
}

/// A view as one container (spec 10 layout).
#[must_use]
pub fn render_view(v: &Viewed, mode: Mode, coins: Option<&CoinEmojis>) -> Vec<Component> {
    render(v, mode, None, coins)
}

/// A view shared publicly by `user`, with `Shared by <@id>` above it.
#[must_use]
pub fn render_shared(
    v: &Viewed,
    user: Id<UserMarker>,
    coins: Option<&CoinEmojis>,
) -> Vec<Component> {
    render(v, Mode::Public, Some(format!("Shared by <@{user}>")), coins)
}

/// One page of a relation, with a select of its entries and page buttons.
#[must_use]
pub fn render_list(p: &RelationPage, data: Option<&DataVersion>) -> Vec<Component> {
    let mut budget = TextBudget::new(TextBudget::MESSAGE);
    let parent = p.relation.parent;
    let foot = budget.take(footer(parent, data));
    let mut body = format!(
        "### {} — {}\nPage {} of {}",
        p.relation.kind.title(),
        display_name(parent, p.parent_name.as_deref(), 150),
        u32::from(p.page) + 1,
        p.pages().max(1)
    );
    if p.entries.is_empty() {
        body.push_str("\nNothing here.");
    }
    let mut used = text_len(&body);
    let room = budget.remaining();
    for e in &p.entries {
        let line = entry_line(e);
        if used + text_len(&line) + 1 > room {
            body.push_str("\n…");
            break;
        }
        used += text_len(&line) + 1;
        body.push('\n');
        body.push_str(&line);
    }
    let body = budget.take(body).unwrap_or_default();

    let mut inner = vec![text(body)];
    if let Some(s) = select(p, false) {
        inner.push(separator());
        inner.push(s);
    }
    let last = p.pages().max(1).saturating_sub(1);
    inner.push(row(vec![
        button(
            ComponentId::Page {
                relation: p.relation,
                page: p.page.saturating_sub(1),
            },
            "◀",
            p.page == 0,
        ),
        button(
            ComponentId::Page {
                relation: p.relation,
                page: p.page.saturating_add(1),
            },
            "▶",
            p.page >= last,
        ),
    ]));
    inner.extend(foot.map(text));
    vec![container(kind_colour(parent.kind()), inner)]
}

/// A short message in our own words: one text display.
#[must_use]
pub fn render_notice(content: &str) -> Vec<Component> {
    vec![text(content.to_owned())]
}
