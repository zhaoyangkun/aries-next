-- 站点设置新增文章历史版本保留上限：默认 50，范围 0–500（0 表示不限制）。
ALTER TABLE site_settings
    ADD COLUMN article_revision_limit int NOT NULL DEFAULT 50
        CHECK (article_revision_limit BETWEEN 0 AND 500);
