-- 评论功能增强：置顶评论、评论点赞计数与访客指纹点赞去重表。

-- ============================================================
-- 1. comments 表新增置顶与点赞计数字段
-- ============================================================
ALTER TABLE comments
    ADD COLUMN is_pinned boolean NOT NULL DEFAULT false;

ALTER TABLE comments
    ADD COLUMN like_count bigint NOT NULL DEFAULT 0 CHECK (like_count >= 0);

-- ============================================================
-- 2. 评论点赞去重表（与评论隐私边界一致：只存客户端指纹 SHA-256）
-- ============================================================
CREATE TABLE comment_likes (
    comment_id bigint NOT NULL REFERENCES comments(id) ON DELETE CASCADE,
    fingerprint_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (comment_id, fingerprint_hash)
);
