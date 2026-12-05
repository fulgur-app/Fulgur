-- Line-ending style a buffer is written back with ('lf', 'crlf' or 'mixed').
-- A CRLF buffer is persisted with LF terminators, so the style must travel with
-- it. NULL for rows written before this column existed, whose buffer holds the
-- text as read from disk and is normalized again on restore.
ALTER TABLE tabs ADD COLUMN line_ending TEXT;
