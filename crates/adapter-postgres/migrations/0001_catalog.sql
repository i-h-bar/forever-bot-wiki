-- The catalog the bot reads. Entity tables carry run columns: the run that
-- first saw the row, the run that last changed it, and the run that removed
-- it (soft delete). No foreign keys: upstream references may dangle.
CREATE SCHEMA catalog;

CREATE TABLE catalog.item (
    id                  int PRIMARY KEY,
    name                text,
    quest_item          bool NOT NULL,
    inventory_type      smallint NOT NULL,
    item_level          smallint,
    required_level      smallint,
    quality             smallint,
    class_id            smallint,
    subclass_id         smallint,
    bonding             smallint,
    sell_price_copper   bigint,
    flavour             text,
    starts_quest        int,
    icon_name           text,
    stats_source        text NOT NULL,
    damage_min          int,
    damage_max          int,
    speed_ms            int,
    is_unique           bool NOT NULL,
    class_mask          int,
    required_skill_line smallint,
    required_skill_rank smallint,
    first_seen_run      bigint NOT NULL,
    last_changed_run    bigint NOT NULL,
    removed_run         bigint
);

CREATE TABLE catalog.npc (
    id               int PRIMARY KEY,
    name             text,
    subname          text,
    level_min        smallint,
    level_max        smallint,
    rank             smallint,
    faction_template int,
    first_seen_run   bigint NOT NULL,
    last_changed_run bigint NOT NULL,
    removed_run      bigint
);

CREATE TABLE catalog.object (
    id               int PRIMARY KEY,
    name             text,
    object_type      int,
    first_seen_run   bigint NOT NULL,
    last_changed_run bigint NOT NULL,
    removed_run      bigint
);

CREATE TABLE catalog.quest (
    id               int PRIMARY KEY,
    title            text,
    level            smallint,
    min_level        smallint,
    races            bigint NOT NULL,
    classes          int NOT NULL,
    side             smallint NOT NULL,
    xp               int,
    money_copper     bigint,
    quest_type       int,
    zone_area        int,
    repeatable       bool NOT NULL,
    first_seen_run   bigint NOT NULL,
    last_changed_run bigint NOT NULL,
    removed_run      bigint
);

CREATE TABLE catalog.item_stat (
    item_id    int,
    stat       text,
    hundredths int NOT NULL,
    PRIMARY KEY (item_id, stat)
);

CREATE TABLE catalog.item_effect_line (
    item_id    int,
    n          smallint,
    trigger    text NOT NULL,
    spell_id   int NOT NULL,
    spell_name text NOT NULL,
    PRIMARY KEY (item_id, n)
);

CREATE TABLE catalog.item_source (
    item_id       int,
    kind          text,
    source_id     int,
    chance_tenths smallint,
    PRIMARY KEY (item_id, kind, source_id)
);
CREATE INDEX item_source_by_source ON catalog.item_source (kind, source_id);

CREATE TABLE catalog.spawn (
    kind      text,
    entity_id int,
    n         int,
    map_id    int NOT NULL,
    x         double precision NOT NULL,
    y         double precision NOT NULL,
    z         double precision,
    ui_map_id int,
    map_x_pct double precision,
    map_y_pct double precision,
    PRIMARY KEY (kind, entity_id, map_id, n)
);
CREATE INDEX spawn_by_ui_map ON catalog.spawn (ui_map_id);

CREATE TABLE catalog.quest_start (
    quest_id  int,
    kind      text,
    entity_id int,
    PRIMARY KEY (quest_id, kind, entity_id)
);
CREATE INDEX quest_start_by_entity ON catalog.quest_start (kind, entity_id);

CREATE TABLE catalog.quest_end (
    quest_id  int,
    kind      text,
    entity_id int,
    PRIMARY KEY (quest_id, kind, entity_id)
);
CREATE INDEX quest_end_by_entity ON catalog.quest_end (kind, entity_id);

CREATE TABLE catalog.quest_objective (
    quest_id int,
    n        smallint,
    kind     text NOT NULL,
    target   int,
    count    int,
    PRIMARY KEY (quest_id, n)
);

CREATE TABLE catalog.quest_prereq (
    quest_id   int,
    pre_id     int,
    mode       text NOT NULL,
    breadcrumb bool NOT NULL,
    PRIMARY KEY (quest_id, pre_id)
);
CREATE INDEX quest_prereq_by_pre ON catalog.quest_prereq (pre_id);

-- count is null when upstream omits it (some reputation rewards).
CREATE TABLE catalog.quest_reward (
    quest_id  int,
    kind      text,
    entity_id int,
    count     int,
    PRIMARY KEY (quest_id, kind, entity_id)
);
CREATE INDEX quest_reward_by_entity ON catalog.quest_reward (kind, entity_id);

CREATE TABLE catalog.quest_step (
    id       text PRIMARY KEY,
    quest_id int NOT NULL,
    n        smallint NOT NULL,
    action   text NOT NULL,
    text     text
);
CREATE INDEX quest_step_by_quest ON catalog.quest_step (quest_id);

CREATE TABLE catalog.zone (
    ui_map_id int PRIMARY KEY,
    map_id    int NOT NULL,
    name      text NOT NULL
);

CREATE TABLE catalog.area (id int PRIMARY KEY, name text NOT NULL);
CREATE TABLE catalog.faction (id int PRIMARY KEY, name text NOT NULL);
CREATE TABLE catalog.map (id int PRIMARY KEY, name text NOT NULL);
