-- P0：站点设置补齐 RSS 全文开关、过时提示阈值与文章版权许可字段。
ALTER TABLE site_settings
    ADD COLUMN rss_full_text boolean NOT NULL DEFAULT false,
    ADD COLUMN outdated_notice_days int NOT NULL DEFAULT 365
        CHECK (outdated_notice_days BETWEEN 0 AND 3650),
    ADD COLUMN license_text text NOT NULL DEFAULT 'CC BY-NC-SA 4.0',
    ADD COLUMN license_url text NOT NULL DEFAULT 'https://creativecommons.org/licenses/by-nc-sa/4.0/';
