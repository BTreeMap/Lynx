-- When an admin promoted the person by hand; null for everyone else.
ALTER TABLE users ADD COLUMN promoted_at bigint;
INSERT INTO users (user_id, auth_method, created_at, updated_at, promoted_at)
SELECT user_id, auth_method, promoted_at, promoted_at, promoted_at FROM admin_users
ON CONFLICT (user_id, auth_method) DO UPDATE SET promoted_at = EXCLUDED.promoted_at;
DROP TABLE admin_users;
