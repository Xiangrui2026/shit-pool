CREATE TABLE question_votes (
    owner_issuer TEXT NOT NULL,
    owner_subject TEXT NOT NULL,
    question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    vote SMALLINT NOT NULL CHECK (vote IN (-1, 1)),
    PRIMARY KEY (owner_issuer, owner_subject, question_id)
);
