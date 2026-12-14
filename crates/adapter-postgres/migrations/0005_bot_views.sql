-- What the bot shows in footers. The bot cannot read meta, so this view,
-- owned by the ingest role, exposes just the latest applied versions.
CREATE VIEW catalog.data_version AS
SELECT forever_db_version, wowf_build
FROM meta.ingest_runs
WHERE outcome = 'applied'
ORDER BY id DESC
LIMIT 1;

-- The zone (or instance map) where each NPC or object has most spawns.
CREATE VIEW catalog.spawn_zone AS
SELECT DISTINCT ON (s.kind, s.entity_id)
       s.kind, s.entity_id, COALESCE(z.name, m.name) AS zone, count(*) AS spawns
FROM catalog.spawn s
LEFT JOIN catalog.zone z ON z.ui_map_id = s.ui_map_id
LEFT JOIN catalog.map m ON m.id = s.map_id
GROUP BY s.kind, s.entity_id, COALESCE(z.name, m.name)
ORDER BY s.kind, s.entity_id, count(*) DESC, zone;
