-- Filled-in spell tooltip text for Use and Chance on hit lines
-- ("Increases Strength by 200 for 12 sec."). NULL when the client has none or
-- the template uses tokens the ingest cannot fill; the bot then shows the name.
ALTER TABLE catalog.item_effect_line ADD COLUMN description text;
ALTER TABLE staging.item_effect_line ADD COLUMN description text;
