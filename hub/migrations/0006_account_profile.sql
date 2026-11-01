-- Generated accounts remain incomplete until the owner selects a handle.
ALTER TABLE accounts ADD COLUMN profile_complete INTEGER NOT NULL DEFAULT 0
    CHECK (profile_complete IN (0, 1));
CREATE UNIQUE INDEX accounts_handle_case_insensitive ON accounts(handle COLLATE NOCASE);
