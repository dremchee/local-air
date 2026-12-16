-- sqlite3 -readonly samples.sqlite3 < scripts/recording/report-recording.sql
.bail on
.headers on
.mode column
PRAGMA query_only=ON;
PRAGMA integrity_check;

SELECT source,datetime(started_ms/1000,'unixepoch') AS start_utc,
       duration_s,round((finished_ms-started_ms)/1000.0,3) AS elapsed_s,
       (duration_s*1000+period_ms-1)/period_ms AS expected_cycles,
       (SELECT count(DISTINCT at_ms) FROM observations) AS recorded_cycles,
       (SELECT count(*) FROM faults) AS errors
FROM capture;

-- Preserve preliminary samples in the DB, exclude them from statistics.
WITH timed AS (
    SELECT *,at_ms-lag(at_ms) OVER (PARTITION BY sensor ORDER BY at_ms) AS gap_ms
    FROM observations
)
SELECT sensor,unit,count(*) AS samples,sum(ready) AS ready,
       round(min(value) FILTER (WHERE ready),3) AS low,
       round(avg(value) FILTER (WHERE ready),3) AS mean,
       round(max(value) FILTER (WHERE ready),3) AS high,
       min(gap_ms) AS min_gap_ms,max(gap_ms) AS max_gap_ms
FROM timed GROUP BY sensor,unit ORDER BY sensor;

SELECT sensor,count(*) AS errors,reason FROM faults GROUP BY sensor,reason;
