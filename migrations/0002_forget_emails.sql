-- Dropping only the column would leave every address in the table's file. A new table takes none along.
CREATE TABLE users_kept (
    user_id text NOT NULL,
    auth_method text NOT NULL,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL,
    PRIMARY KEY (user_id, auth_method)
);
INSERT INTO users_kept SELECT user_id, auth_method, created_at, updated_at FROM users;
DROP TABLE users;
ALTER TABLE users_kept RENAME TO users;
ALTER INDEX users_kept_pkey RENAME TO users_pkey;
