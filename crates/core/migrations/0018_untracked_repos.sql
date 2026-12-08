-- Repos the user untracked: kept out of the Inbox and the clone scan until added again.
CREATE TABLE untracked_repos (
    name TEXT PRIMARY KEY COLLATE NOCASE
) STRICT;
