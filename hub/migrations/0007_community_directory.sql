-- Separate unverified browser submissions from cryptographic server registrations.
CREATE TABLE community_servers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
    address TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL CHECK(length(description) <= 500),
    owner_id TEXT NOT NULL REFERENCES accounts(user_id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
);
CREATE INDEX community_servers_owner ON community_servers(owner_id);
