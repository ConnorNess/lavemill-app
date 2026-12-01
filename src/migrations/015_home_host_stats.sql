ALTER TABLE users ADD COLUMN show_host_stats INTEGER NOT NULL DEFAULT 1
    CHECK (show_host_stats IN (0, 1));
