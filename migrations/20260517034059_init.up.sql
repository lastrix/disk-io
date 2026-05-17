-- Add up migration script here
CREATE SEQUENCE files_seq;
CREATE TABLE files(
    id BIGINT NOT NULL DEFAULT nextval('files_seq'::regclass),
    storage_key TEXT NOT NULL,
    user_id BIGINT NOT NULL,
    filename TEXT NOT NULL,
    sha512 TEXT NOT NULL,
    size BIGINT NOT NULL,
    ok BOOL NOT NULL DEFAULT FALSE,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT CURRENT_TIMESTAMP,
    deleted_at TIMESTAMP WITH TIME ZONE
);

ALTER TABLE files ADD CONSTRAINT file__pk PRIMARY KEY (id);
CREATE UNIQUE INDEX file__user_filname__uk ON files(user_id, filename);
