-- Keyword search over what was typed and the newest transcript.
--
-- One configuration for every language: words are kept whole (no stemming,
-- which would need to know the language) and accents are dropped, so that
-- "gravacao" finds "gravação" and English and Portuguese share one search.

CREATE EXTENSION IF NOT EXISTS unaccent;

CREATE TEXT SEARCH CONFIGURATION om_search (COPY = simple);
ALTER TEXT SEARCH CONFIGURATION om_search
    ALTER MAPPING FOR asciiword, word, numword, asciihword, hword, numhword,
                      hword_asciipart, hword_part, hword_numpart
    WITH unaccent, simple;
