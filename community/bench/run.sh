#!/usr/bin/env bash
# Benchmark RLS/FTS trên DB bench (dữ liệu giả). Dùng: ./run.sh  (cần cluster tại 127.0.0.1:55432)
P="-h 127.0.0.1 -p 55432 -d bench -q"
run() { # label role n query
  psql $P -U "$2" -v ON_ERROR_STOP=1 <<SQL 2>&1 | grep -E "NOTICE|ERROR" | sed 's/^psql:.*NOTICE:  //'
DO \$\$ DECLARE t0 timestamptz; d double precision[] := '{}'; u uuid; c uuid; arr uuid[]; rows int; tot bigint := 0;
BEGIN
  PERFORM setseed(0.5);
  FOR i IN 1..$3 LOOP
    SELECT id INTO u FROM users OFFSET floor(random()*5000) LIMIT 1;
    PERFORM set_config('app.user_id', u::text, true);
    SELECT array_agg(community_id) INTO arr FROM memberships WHERE user_id = u;
    c := arr[1 + floor(random()*cardinality(arr))::int];
    t0 := clock_timestamp();
    EXECUTE \$qq\$ $4 \$qq\$ USING c, arr;
    GET DIAGNOSTICS rows = ROW_COUNT; tot := tot + rows;
    d := d || (extract(epoch FROM clock_timestamp() - t0) * 1000);
  END LOOP;
  RAISE NOTICE '% | % | n=% p50=%ms p95=%ms max=%ms avgrows=%', '$1', '$2', $3,
    round((SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY x) FROM unnest(d) x)::numeric,2),
    round((SELECT percentile_cont(0.95) WITHIN GROUP (ORDER BY x) FROM unnest(d) x)::numeric,2),
    round((SELECT max(x) FROM unnest(d) x)::numeric,2), tot/$3;
END \$\$;
SQL
}
LIST="SELECT id,title FROM questions WHERE community_id = \$1 AND status IN ('open','closed') ORDER BY last_activity_at DESC, id DESC LIMIT 20"
FTS_RLS="SELECT id,title FROM questions WHERE search_tsv @@ websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo')) ORDER BY ts_rank(search_tsv, websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo'))) DESC LIMIT 20"
FTS_BASE="SELECT id,title FROM questions WHERE community_id = ANY(\$2) AND search_tsv @@ websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo')) ORDER BY ts_rank(search_tsv, websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo'))) DESC LIMIT 20"
FTS_ONE="SELECT id,title FROM questions WHERE community_id = \$1 AND search_tsv @@ websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo')) ORDER BY ts_rank(search_tsv, websearch_to_tsquery('simple', immutable_unaccent('kiem toan noi bo'))) DESC LIMIT 20"
TRGM="SELECT id,title FROM questions WHERE community_id = \$1 AND immutable_unaccent(title) % immutable_unaccent('kiem toan danh gia noi bo chat luong') ORDER BY similarity(immutable_unaccent(title), immutable_unaccent('kiem toan danh gia noi bo chat luong')) DESC LIMIT 5"
N=${N:-200}
run "list-community"      community_worker $N "$LIST"
run "list-community"      community_app    $N "$LIST"
run "fts-one-community"   community_worker $N "$FTS_ONE"
run "fts-one-community"   community_app    $N "$FTS_ONE"
run "fts-all-visible"     community_worker $N "$FTS_BASE"
run "fts-all-visible"     community_app    $N "$FTS_RLS"
run "trgm-dup-suggest"    community_worker $N "$TRGM"
run "trgm-dup-suggest"    community_app    $N "$TRGM"

SEL="'kiem toan danh gia noi bo chat luong'"
FTS6_RLS="SELECT id,title FROM questions WHERE search_tsv @@ websearch_to_tsquery('simple', immutable_unaccent($SEL)) ORDER BY ts_rank(search_tsv, websearch_to_tsquery('simple', immutable_unaccent($SEL))) DESC LIMIT 20"
FTS6_BASE="SELECT id,title FROM questions WHERE community_id = ANY(\$2) AND search_tsv @@ websearch_to_tsquery('simple', immutable_unaccent($SEL)) ORDER BY ts_rank(search_tsv, websearch_to_tsquery('simple', immutable_unaccent($SEL))) DESC LIMIT 20"
run "fts7-terms-all-visible" community_worker $N "$FTS6_BASE"
run "fts7-terms-all-visible" community_app    $N "$FTS6_RLS"
run "fts7-terms-explicit-filter+RLS" community_app $N "$FTS6_BASE"
