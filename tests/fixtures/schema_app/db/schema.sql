CREATE TABLE users (
  id UUID PRIMARY KEY,
  email TEXT NOT NULL UNIQUE,
  display_name TEXT
);

CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  user_id UUID NOT NULL,
  total NUMERIC(10,2) DEFAULT 0,
  FOREIGN KEY (user_id) REFERENCES users(id)
);
