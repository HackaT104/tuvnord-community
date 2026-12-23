\set ON_ERROR_STOP on
DROP DATABASE IF EXISTS vitest; CREATE DATABASE vitest;
\c vitest
CREATE EXTENSION unaccent; CREATE EXTENSION pg_trgm;
CREATE FUNCTION immutable_unaccent(text) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
 AS $$ SELECT public.unaccent('public.unaccent'::regdictionary, $1) $$;
\echo '--- 1) unaccent on Vietnamese (incl. đ, ư, ơ, stacked tone marks)'
SELECT immutable_unaccent('kiểm toán đánh giá an toàn thông tin ISO/IEC 27001 Đào tạo Người học Nguyễn Thị Hương ữ ặ ệ') AS folded;
\echo '--- 2) NFD (decomposed) input, as some keyboards/clients emit'
SELECT immutable_unaccent(normalize('kiểm toán đánh giá', NFD)) AS folded_nfd;
CREATE TABLE q(id serial, title text, body text,
  tsv tsvector GENERATED ALWAYS AS (
    setweight(to_tsvector('simple', immutable_unaccent(coalesce(title,''))), 'A') ||
    setweight(to_tsvector('simple', immutable_unaccent(coalesce(body,''))), 'C')) STORED);
CREATE INDEX q_tsv ON q USING gin(tsv);
CREATE INDEX q_title_trgm ON q USING gin (immutable_unaccent(title) gin_trgm_ops);
INSERT INTO q(title, body) VALUES
 ('Làm thế nào để kiểm toán nội bộ theo ISO 27001?', 'Cần bằng chứng khách quan trước khi đóng sự không phù hợp.'),
 ('Đánh giá rủi ro an toàn thông tin', 'Phương pháp đánh giá và xử lý rủi ro.'),
 ('Quy trình hành động khắc phục', 'Kiểm tra hiệu lực của hành động khắc phục.');
\echo '--- 3) FTS: query WITHOUT diacritics must match titles WITH diacritics'
SELECT id, title FROM q WHERE tsv @@ plainto_tsquery('simple', immutable_unaccent('kiem toan')) ORDER BY ts_rank_cd(tsv, plainto_tsquery('simple', immutable_unaccent('kiem toan'))) DESC;
\echo '--- 4) FTS: query WITH diacritics'
SELECT id FROM q WHERE tsv @@ plainto_tsquery('simple', immutable_unaccent('đánh giá rủi ro'));
\echo '--- 5) pg_trgm similarity for duplicate suggestions (typed without accents, typo)'
SELECT id, round(similarity(immutable_unaccent(title), immutable_unaccent('lam the nao de kiem toan noi bo ISO27001')),2) AS sim FROM q ORDER BY sim DESC;
\echo '--- 6) Known limitation check: word-form variants / no stemming (expected NO match)'
SELECT count(*) AS matches_for_"kiem tra" FROM q WHERE tsv @@ plainto_tsquery('simple', 'kiem tra viec');
