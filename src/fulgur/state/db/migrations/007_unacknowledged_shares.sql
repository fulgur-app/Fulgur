-- Shares decrypted and opened whose download acknowledgement the server never
-- received. The server keeps announcing them until it gets one, so they are
-- remembered across launches to be acknowledged instead of delivered again.
CREATE TABLE unacknowledged_shares (
    -- Sync profile the share was received through; share ids are only unique per server.
    profile_id TEXT NOT NULL,
    share_id   TEXT NOT NULL,
    PRIMARY KEY (profile_id, share_id)
) STRICT;
