CREATE TABLE forum_boards (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    description TEXT NOT NULL DEFAULT '' CHECK (char_length(description) <= 240),
    position INTEGER NOT NULL CHECK (position >= 0),
    archived BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE UNIQUE INDEX forum_boards_name_idx ON forum_boards (lower(name));

INSERT INTO forum_boards (name, description, position) VALUES
    ('题目讨论', '交流题目的思路、解法和证明。', 10),
    ('学习交流', '讨论备考、课程和学习方法。', 20),
    ('题库勘误', '反馈题干、解答和来源问题。', 30);

CREATE TABLE forum_posts (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    board_id INTEGER NOT NULL REFERENCES forum_boards (id),
    author_issuer TEXT NOT NULL,
    author_subject TEXT NOT NULL,
    author TEXT NOT NULL,
    title TEXT NOT NULL CHECK (char_length(title) BETWEEN 1 AND 160),
    body TEXT NOT NULL CHECK (char_length(body) BETWEEN 1 AND 60000),
    tags TEXT[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 10),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    active_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked BOOLEAN NOT NULL DEFAULT FALSE,
    hidden BOOLEAN NOT NULL DEFAULT FALSE,
    deleted_at TIMESTAMPTZ
);
CREATE INDEX forum_posts_active_idx ON forum_posts (active_at DESC, id DESC)
    WHERE NOT hidden AND deleted_at IS NULL;
CREATE INDEX forum_posts_board_idx ON forum_posts (board_id, active_at DESC, id DESC)
    WHERE deleted_at IS NULL;
CREATE INDEX forum_posts_tags_idx ON forum_posts USING GIN (tags)
    WHERE NOT hidden AND deleted_at IS NULL;

CREATE TABLE forum_post_questions (
    post_id INTEGER NOT NULL REFERENCES forum_posts (id) ON DELETE CASCADE,
    question_id INTEGER NOT NULL REFERENCES questions (id),
    position INTEGER NOT NULL CHECK (position >= 0),
    PRIMARY KEY (post_id, question_id)
);
CREATE INDEX forum_post_questions_question_idx ON forum_post_questions (question_id, post_id);

CREATE TABLE forum_replies (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    post_id INTEGER NOT NULL REFERENCES forum_posts (id) ON DELETE CASCADE,
    author TEXT NOT NULL,
    author_issuer TEXT NOT NULL,
    author_subject TEXT NOT NULL,
    body TEXT NOT NULL CHECK (char_length(body) BETWEEN 1 AND 8000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX forum_replies_post_idx ON forum_replies (post_id, id);
