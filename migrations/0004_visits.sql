-- Visits of one link in one hour from one place. A null is a detail nobody knows. Two nulls are the same
-- key, or every batch would add another row for the same visits.
CREATE TABLE visits (
    short_code text NOT NULL,
    time_bucket bigint NOT NULL,
    country_code text,
    region text,
    city text,
    asn bigint,
    ip_version integer NOT NULL,
    visit_count bigint NOT NULL,
    UNIQUE NULLS NOT DISTINCT (short_code, time_bucket, country_code, region, city, asn, ip_version)
);

INSERT INTO visits
SELECT short_code, time_bucket, NULLIF(country_code, '<dropped>'), NULLIF(region, '<dropped>'),
       NULLIF(city, '<dropped>'), asn, ip_version, sum(visit_count)
FROM analytics
GROUP BY 1, 2, 3, 4, 5, 6, 7;

DROP TABLE analytics;

-- The key answers these reads as well, but this index is a fraction of its size.
CREATE INDEX visits_short_code_time ON visits (short_code, time_bucket);
