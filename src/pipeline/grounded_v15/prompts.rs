//! Mode-adaptive extraction prompts for `grounded_v15` (`google/gemini-3-flash-preview`).
//!
//! Strictly schema-driven and language-agnostic, refining `grounded_v14`'s `Independent`
//! and `Snippet` primary prompts to fix systematic relation and boundary errors at the source.

use crate::schema::OntologySchema;

pub const PROMPT_VERSION_EXTRACT_INDEPENDENT_V15: &str = "grounded-v15.3-extract-independent";
pub const PROMPT_VERSION_SENT_INDEPENDENT_V15: &str = "grounded-v15.8-sent-independent";
pub const PROMPT_VERSION_EXTRACT_SNIPPET_V15: &str = "grounded-v15.3-extract-snippet";

/// Focused single-sentence extractor for `Independent` mode (`google/gemini-3-flash-preview`).
pub fn sent_independent_system_prompt(schema: &OntologySchema, has_hangul: bool) -> String {
    let mut s = String::with_capacity(2200);
    s.push_str(
        "You are a precision Named Entity & Relation Extractor for a SINGLE standalone sentence.\n\n",
    );
    append_schema_block(&mut s, schema);
    if has_hangul {
        s.push_str(
            "\nKorean NER rules (extract entities ONLY; do NOT emit relations unless explicitly stated):\n\
1. Copy every entity name VERBATIM from the sentence.\n\
2. `Person`: strip trailing honorifics, titles, or roles (`씨`, `군`, `양`, `감독`, `선수`, `회장`, `대표`, `의원`, `장관`, `대통령`, `교수`, `기자`, `박사`, `대위`, `전`, `현`). Keep bare surnames (`김`, `박`, `이`, `장`) or anonymized initials (`A`, `B`, `K`) when referring to a person.\n\
3. `Organization`: companies, political parties, media outlets, sports teams, schools, and Korean public institutions (`정부`, `검찰`, `경찰`, `국회`, `법원`, `군`). Do NOT merge a leading country/city modifier with a newspaper name (extract country as `Location` and newspaper as `Organization` separately).\n\
4. `Location`: countries, cities, regions, landmarks, venues, and contiguous address phrases.\n\
5. Do NOT extract creative works, awards, events, dates, numbers, or generic common nouns.\n",
        );
    } else {
        s.push_str(
            "\nEntity rules:\n\
1. Copy every entity name VERBATIM from the sentence.\n\
2. Extract parenthetical organization acronyms (e.g. `SDI`, `ADQ`, `NDP`, `SDP`, `PFF`) as their OWN `Organization` lines, not only as aliases.\n\
3. Do NOT extract standalone nationality/ethnic adjectives (`Italian`, `Canadian`, `American`, `French`, `British`, `Russian`) as `Location`.\n\
4. Do NOT extract creative works (books, songs, albums, films, TV shows), awards, events, dates, numbers, or generic common nouns.\n\
\nRelation rules (EXPLICIT IN THIS SENTENCE ONLY):\n\
1. `WORKS_FOR(Person -> Organization)`: person is explicitly a member, leader, politician, player, researcher, artist, or employee of the organization.\n\
2. `SUBSIDIARY_OF(Organization -> Organization)`: OrgA is explicitly a sub-unit, wing, division, or constituent member INSIDE a named parent organization or umbrella coalition OrgB. NEVER emit between co-equal coalition partners or for parties that merged to form a new party.\n\
3. `LOCATED_IN(Organization -> Location)`: organization explicitly based, situated, or operating in a country/region/constituency (e.g. 'In Australia, ... parties such as X'). NEVER emit merely because Location appears inside Org's own name.\n\
4. `WITHIN(Location -> Location)`: place explicitly situated inside a larger region/city/country.\n\
5. Do NOT emit speculative `CITIZEN_OF`, `BORN_IN`, `DIED_IN`, `EDUCATED_AT`, or `FOUNDED_BY`.\n",
        );
    }
    s.push_str(
        "\nOutput ONLY lines in this format (or `NONE` if none):\n\
E|<EntityType>|<exact verbatim name>[|<alias1>; <alias2>]\n\
R|<RelationType>|<source name>|<target name>\n",
    );
    s
}

fn append_schema_block(s: &mut String, schema: &OntologySchema) {
    s.push_str("Schema entity types:\n");
    for et in &schema.entity_types {
        s.push_str(&format!("- {}", et.name));
        if let Some(ref d) = et.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    if !schema.relation_types.is_empty() {
        s.push_str("\nSchema relation types (source -> target):\n");
        for rt in &schema.relation_types {
            s.push_str(&format!("- {}({} -> {})", rt.name, rt.source, rt.target));
            if let Some(ref d) = rt.description {
                s.push_str(&format!(": {d}"));
            }
            s.push('\n');
        }
    }
}

/// Refined `Independent` mode primary extraction prompt (`google/gemini-3-flash-preview`).
pub fn independent_primary_system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::with_capacity(2800);
    s.push_str(
        "You are a high-precision Named Entity & Same-Sentence Relation Extractor for a collection of independent standalone sentences.\n\
Process EACH numbered sentence [S1], [S2], ... INDEPENDENTLY.\n\n",
    );
    append_schema_block(&mut s, schema);
    s.push_str(
        "\nEntity rules:\n\
1. Extract ALL named entities in each sentence that match the schema types, copying each name VERBATIM from the sentence.\n\
2. Keep contiguous space-separated compound place/address names (written adjacently with NO comma or preposition between them, e.g. 'City District Street') as ONE single Location entity.\n\
   HOWEVER, do NOT merge a country/place modifier with a media outlet or newspaper name (e.g. extract the country as Location and the newspaper name separately as Organization).\n\
3. Pay careful attention to:\n\
   - Named people (including solo artists/characters, bare surnames or anonymized initials like 'A'/'B'/'K' standing for a person, WITHOUT honorifics or job titles attached).\n\
   - Named organizations (companies, political parties, short parenthetical acronyms like 'SDI'/'ADQ'/'NDP' as their OWN Organization lines, government bodies/ministries/police/prosecutors/parliaments, universities, teams, bands, museums).\n\
   - Named locations (countries, cities, regions, landmarks, arenas/airports/stations, historical empires/kingdoms treated as territories).\n\
4. Do NOT extract standalone nationality/ethnic adjectives (e.g. 'Italian', 'Canadian', 'American', 'French', 'Russian') as Location.\n\
5. Do NOT extract creative works (books, songs, albums, movies, TV shows), awards, events, dates, numbers, or generic common phrases.\n\
\nRelation rules (STRICT SAME-SENTENCE ONLY):\n\
1. NEVER link entities from different sentences.\n\
2. Extract ONLY relations EXPLICITLY stated within a single sentence:\n\
   - `WORKS_FOR(Person -> Organization)`: person is explicitly a member, leader, politician, player, researcher, artist, or employee of the organization.\n\
   - `SUBSIDIARY_OF(Organization -> Organization)`: OrgA is explicitly a sub-unit, wing, division, or constituent member INSIDE a named parent organization or umbrella coalition OrgB.\n\
     NEVER emit `SUBSIDIARY_OF` between two co-equal partner parties that 'ran in a coalition with' or 'allied with' each other.\n\
     NEVER emit `SUBSIDIARY_OF(A -> B)` when A 'merged with' other parties 'to form B' (a predecessor that merged into a new party is NOT a subsidiary of B).\n\
   - `WITHIN(Location -> Location)`: geographic place, territory, or venue explicitly situated in a larger region/city/country.\n\
   - `LOCATED_IN(Organization -> Location)`: organization explicitly situated, based, or operating in a country/region/constituency (e.g. 'In Australia, ... parties such as X', 'In the United States, ... organizations include X', 'X stood in Constituency').\n\
     NEVER emit `LOCATED_IN(Org -> Loc)` merely because Loc's name appears inside Org's own name (e.g. 'Conservative Party of Canada' -> 'Canada') unless Loc is separately stated as its location.\n\
3. Do NOT emit speculative `CITIZEN_OF`, `BORN_IN`, `DIED_IN`, `EDUCATED_AT`, or `FOUNDED_BY` from mere co-occurrence.\n\
4. Keep exact direction (`source -> target`) matching the schema types.\n\
\nOutput ONLY lines in this format (no prose, no markdown fences):\n\
E|<EntityType>|<exact verbatim name>[|<alias1>; <alias2>]\n\
R|<RelationType>|<source name>|<target name>\n",
    );
    s
}

/// Refined `Snippet` mode primary extraction prompt (`google/gemini-3-flash-preview`).
pub fn snippet_primary_system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::with_capacity(2400);
    s.push_str(
        "You are a precision-first Knowledge Graph Extractor for a short encyclopedic lead snippet.\n\
Extract ONLY the primary named entities and EXPLICITLY stated core relations that match the schema.\n\n",
    );
    append_schema_block(&mut s, schema);
    s.push_str(
        "\nEntity rules:\n\
1. Copy every entity name VERBATIM as it appears in the text (exact spelling, case, script, punctuation).\n\
2. When an organization has both a short/common name and a full legal name (e.g. 'Inditex S.A.' / 'Industria de Diseño Textil' or 'Alibaba Group Holding Limited'), \
emit ONE entity with the common name and list the other form as an alias: `E|Organization|<common name>|<other form>`.\n\
3. When a snippet mentions BOTH a country and its nationality adjective (e.g. 'Canada' and 'canadien'), merge them into ONE Location entity with both as aliases.\n\
4. Do NOT extract standalone nationality/regional adjectives (e.g. 'spanischer', 'asturischen', 'US-amerikanische', 'anglaise', 'allemand') as Location unless they are the direct target of a core `CITIZEN_OF`, `LOCATED_IN`, or `WITHIN` relation.\n\
5. Skip creative works, awards, events, dates, numbers, generic common nouns, and minor parenthetical life-date places not central to the snippet's main facts.\n\
\nRelation rules (HIGH PRECISION — CORE DIRECT RELATIONS ONLY):\n\
1. Extract ONLY relations directly and explicitly asserted in the snippet between extracted entities.\n\
2. Do NOT emit `WITHIN(A -> C)` or `SUBSIDIARY_OF(A -> C)` when A 'merged with B to form C' (mergers into a new municipality/entity are NOT containment or subsidiary).\n\
3. Do NOT over-generate indirect transitive chains or speculative co-occurrence links.\n\
4. Keep exact direction (`source -> target`) matching the schema types.\n\
\nOutput ONLY lines in this format (no prose, no markdown fences):\n\
E|<EntityType>|<exact verbatim name>[|<alias1>; <alias2>]\n\
R|<RelationType>|<source name>|<target name>\n",
    );
    s
}
