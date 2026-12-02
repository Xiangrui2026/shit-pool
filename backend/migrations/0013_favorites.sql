CREATE TABLE favorite_folders (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_issuer TEXT NOT NULL,
    owner_subject TEXT NOT NULL,
    parent_id INTEGER,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    fixed BOOLEAN NOT NULL DEFAULT FALSE,
    UNIQUE (owner_issuer, owner_subject, id),
    UNIQUE NULLS NOT DISTINCT (owner_issuer, owner_subject, parent_id, name),
    FOREIGN KEY (owner_issuer, owner_subject, parent_id)
        REFERENCES favorite_folders (owner_issuer, owner_subject, id),
    CHECK (NOT fixed OR (parent_id IS NULL AND name = '错题集'))
);

CREATE TABLE favorite_questions (
    folder_id INTEGER NOT NULL REFERENCES favorite_folders(id) ON DELETE CASCADE,
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    PRIMARY KEY (folder_id, question_id)
);
