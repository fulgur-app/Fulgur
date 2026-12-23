-- Language the user picked for the tab (a `SupportedLanguage` key), which
-- replaces detection on restore and reload. NULL when the language follows the
-- file, as for every row written before this column existed.
ALTER TABLE tabs ADD COLUMN language_override TEXT;
