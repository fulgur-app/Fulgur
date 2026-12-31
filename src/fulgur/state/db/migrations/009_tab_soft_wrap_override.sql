-- Soft wrap choice made for the tab alone (0 or 1), which replaces the setting.
-- NULL when the tab follows the setting, as for every row written before this
-- column existed.
ALTER TABLE tabs ADD COLUMN soft_wrap_override INTEGER;
