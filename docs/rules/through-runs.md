# Through-run rule inventory: `jdf.through_runs`

Status: **implemented** (`crates/jr-overlay/src/through_run/`). Unlike the other inventories this
one has no F# reference: F# JrUtil published the whole run under the national line.

This file owns `THRU-R001` to `THRU-R099`. Neighbouring inventories: `docs/rules/jdf-merge.md`
(the international filter, JDF-R269–R281, which decides which calls abroad the national trip
keeps), `docs/rules/overlay.md` (the regional overlay, which runs after this pass),
`docs/rules/czptt.md` (CZPTT-R082, the same in-seat link between the parts of a train).

## What a through run is

Some cross-border buses change their public line at a stop abroad. Line 001398 runs from Teplice
to Altenberg Bahnhof as DÚK 398, and the same bus continues to Dresden as the VVO's 360. The
national timetable lists the whole run under 001398; the foreign feed (DELFI) lists the 360 part
with its own stops and times. The pass publishes each part under its own line: the national trip
is cut at the stop where the line changes, the foreign part is added from the foreign feed, and
the two are joined by an in-seat transfer (GTFS `transfer_type` 4).

Inputs:

- the timetable after the operator split (JDF-R484), before route presentation and before the
  filtered feed is copied off, so both packages carry the split;
- the reviewed runs file (`jrunify-ext-geodata/through-runs/through-runs-v1.toml`): per run the
  CIS line, the national join stop by its published name, and the foreign agency, line and join
  stop by name, and the foreign stops' country. Names, because they read the same in both
  timetables, while a foreign trip ID lasts one timetable release at best;
- the foreign GTFS feed (the build's DELFI subset, from Mobility Database `mdb-3215`) and its key
  namespace prefix (`delfi`, THRU-R008);
- `policy/overlay/through-runs.toml`.

#### THRU-R001 Selection

- **What**: the national trips are the trips of the routes keyed `cis:line` = the run's line that
  call once (as a passenger call) at a place named as the run's join, with calls on both sides of
  it, and run on some day. Every call on one side of the join must be abroad (a place with a
  country other than the JDF policy's `domestic_country`) and some call on the other at home (no
  country, or the domestic one): the side abroad is the one a foreign part replaces.

  The foreign trips are the trips of the routes with the run's `route_short_name` whose agency
  has the run's `agency_name` (a route without an agency counts when the feed has one agency)
  that do not pass the join stop (a stop with the join name, or whose parent station has it):
  they call there once as their first or last call, or not at all. One ending at the join can
  replace the national calls before it; one starting there, those after it; one not calling
  there can only be a further leg (THRU-R007).
- **Why**: a foreign trip passing the join has no part to replace. Times alone do not say
  which way a national trip runs: Dubí's minutes on a Teplice – Dresden trip match DELFI minutes
  on the Dresden side of an arriving 360.
- **Diagnostic**: `through_run_unmatched` (warning, subject the run) when either side is empty.
- **Pinned by**: `thru_r001_*`.

#### THRU-R002 Pairing by time

- **What**: on a day both run, a foreign part (one or more legs, THRU-R007) on the national
  trip's side abroad fits it when
  - their times at the join agree (the arrival for a part ending there, the departure for one
    starting there);
  - it covers the national trip's foreign side: it departs no later than the national trip's
    first departure (or arrives no earlier than its last arrival), give or take
    `maximum_end_difference_seconds`;
  - at least two of the national trip's calls on that side (one, if it has only one) have a time
    that one of the part's calls shares.

  Times agree within `maximum_time_difference_seconds`. Each day a national trip pairs with its
  best fit: the fewest changes, then the most agreeing calls, then the least difference summed
  over the join and the agreeing calls. A day with a tie for best, or on which one foreign leg is
  in the best parts of two national trips, pairs neither.
- **Why**: stop names differ between the feeds (`Possendorf,,Hauptstr.` and `Possendorf
  Kastanienallee`); the minutes along the shared section do not, apart from the odd outer stop
  (DELFI has Dresden Hbf three minutes off the timetable on some runs, and has the 07:44 from
  Altenberg end at Ammonstraße at 08:46 where the timetable reaches Dresden Hbf at 08:49). A
  part that covers only part of the way (DELFI's Dippoldiswalde – Altenberg legs, half an hour
  short) does not pair, so the national trip keeps the rest. DELFI runs two versions
  of some runs on one day, minutes apart (its holiday and school-day calendars overlap on
  17–18.12.2026): the nearer one is the bus.
- **Constants**: `maximum_time_difference_seconds` = 60, `maximum_end_difference_seconds` = 600.
- **Diagnostic**: `through_run_ambiguous` (warning, subject the national trip, with the days).
- **Pinned by**: `thru_r002_*`.

#### THRU-R003 Unpaired days keep the whole trip

- **What**: a national trip's paired days are grouped by the foreign call pattern they pair with
  (stop names and times; DELFI repeats one run under several trip IDs for different weeks). Each
  group is one part, split off under `<trip>:through`; where a trip has several parts, 8 hex of
  the foreign legs' stop names and times follow (`<trip>:through:<8 hex>`). The trip keeps its
  unpaired days whole; when it has none it is retired. No name depends on the days, which move
  with every DELFI release.
- **Why**: the free DELFI feed covers about four weeks; the national timetable the whole year. A
  day without the foreign part is better served by the whole national trip than by half a run.
- **Diagnostic**: `through_run_unpaired` (warning) for unpaired days the foreign feed's window
  (OVL-R020) covers; `through_run_beyond_feed` (info) for days past it.
- **Pinned by**: `thru_r003_*`.

#### THRU-R004 Cutting the national trip

- **What**: each part loses its calls on the foreign side of the join (`RemoveCalls`); the join
  call stays, so the part starts or ends there.
- **Pinned by**: `thru_r004_*`.

#### THRU-R005 Adding the foreign part

- **What**: per part, a trip `<national trip>:<foreign line>` (`jdf:trip:001398:261213:109:360`,
  with the part's 8 hex behind it where the trip has several parts) on the part's days,
  with the foreign trip's calls from its first call to the join or from the join to its last,
  its times as the feed states them (each call both, a missing one the other's, as GTFS needs
  at a trip's ends), the headsign of THRU-R010, its wheelchair and bicycle
  flags, and the national trip's direction. The join call is the national trip's join call
  (place, boarding point, pickup and drop-off), so both parts share it and the leg's join is
  open as the bus is: a rider may board the leg towards home at the join and leave the leg
  abroad there. The feed's other ends stay closed (no drop-off at the first call, no pickup at
  the last). Other calls are at the feed's own stops: a place per DHID station
  (`delfi:stop:de:14628:1400`, under the spec's `key_namespace`; `identity::native`), named by
  R009 after its first called stop, at the centre of the feed's stops of that station, in the
  run's foreign country, and a boarding point per stand (`delfi:stop:de:14628:1400:0:4`) with the
  feed's position and platform code. A stop ID that names no stand boards at the station's
  unspecified point. Runs share the stations they both call at. The trips run under one route per
  run, `jdf:route:<line>:through:<foreign line>`, with the foreign line number as its short name,
  the agency, mode and route type of the first paired national trip's route, and the policy's
  `foreign_route_colours`.
- **Why**: the bus is run by the national line's operator throughout; the foreign feed names
  only the integrated transport system. IDs are derived from what stays stable: the national
  trip and the DHIDs. DELFI's trip numbers do not name a run: of the 65 runs of the 360 at
  Altenberg (release of 2026-12-19), 10 have one number on weekdays and another at weekends and
  holidays, and 12 of the 58 numbers are used for several runs a day.
- **Constants**: `foreign_route_colours` = `00695c` on `ffffff`, the cross-border bus colours of
  the national lines (`jdf_convert.toml`); the foreign feed's colours, if any, are its system's.
- **Pinned by**: `thru_r004_r005_*`, `thru_r005_the_legs_join_call_boards_as_the_national_one`.

#### THRU-R006 In-seat link

- **What**: a transfer of kind `InSeat` from the earlier part to the later one, with no stops (as
  CZPTT-R082).
- **Pinned by**: `thru_r006_*`.

#### THRU-R007 Changes abroad

- **What**: a foreign part may be more than one of the feed's trips. A trip starting or ending
  at the join is a part; it extends away from the join by a trip of the same line that does not
  call at the join and meets it at a stop of the same name, arriving there no more than
  `maximum_change_seconds` before the next leg leaves, on a day both run, up to
  `maximum_changes` times. Feed trips with the same calls are one leg on the union of their days.
  Each leg is added as in THRU-R005 (the further ones named by their changes from the join), and
  consecutive legs are linked by a timed transfer (GTFS `transfer_type` 1, minimum time 0) at the
  change stop. THRU-R002 prefers the part with the fewest changes.
- **Why**: RVSOE runs some 360 trips as an articulated bus Dresden – Dippoldiswalde and a
  standard one on to Altenberg, with a guaranteed connection two minutes apart; DELFI lists the
  two buses, the national timetable shows one through bus.
- **Constants**: `maximum_changes` = 1, `maximum_change_seconds` = 300.
- **Diagnostic**: `through_run_change` (info, subject the national trip, with the change stops
  and the days).
- **Pinned by**: `thru_r007_*`.

#### THRU-R008 Keys of the added legs

- **What**: each added leg gets the key `<namespace>:gtfs_trip_id` (the spec's
  `[jdf.through_runs] key_namespace`) = the feed trip's `trip_id`, per contiguous run of the
  days the feed trip and the leg share, binding `source_native`, as the overlay keys the trips it
  adds (OVL-R112). A leg merged from several feed trips with the same calls (THRU-R007) carries
  each one's ID on that trip's own days.
- **Why**: DELFI's realtime names its trips by `trip_id`; the 360 legs of 001398 are DELFI
  trips, and DELFI's cross-border trips are keyed the same way by the overlay (OVL-R137, R138).
- **Constants**: none; the namespace must be in the serving contract (`delfi:gtfs_trip_id`).
- **Diagnostic**: none (the summary's `keys_added`).
- **Pinned by**: `thru_r008_each_added_leg_is_keyed_by_its_feed_trip`.

#### THRU-R009 Foreign stop names in the Czech comma style

- **What**: an added place (R005) is named as Czech timetables write names
  (`TownPositions::czech_name`): a name without a comma whose leading words are a town is written
  `Town,rest`, and a comma the name has loses the spaces around it (`Lohberg, Oberlohberg`). The
  leading words are a town by the first of three tiers that finds one:
  1. a town of `gazetteer/eur_towns_countries.csv` with a position within `town_metres` of the
     place, or a name the gazetteer knows only without a position (Dresden, Altenberg), the
     longest such;
  2. the end of a gazetteer name with a position within `town_metres`, past its first word
     (`Bärenfels` of `Kurort Bärenfels`, `Oberhäslich` of `zu Oberhäslich`), the longest such;
  3. the leading words of another stop of the foreign feed within `neighbour_metres` whose name
     goes on differently (`Obercarsdorf` of `Obercarsdorf Bahnhof` and `Obercarsdorf
     Bahnbrücke`), the shortest such.

  In every tier the cut must be one the word lists of `data/names/town_comma.toml` allow: no
  joining word on either side (`Furth im Wald`, `Grünau bei Luhe` stay whole), no town ending
  (Polish `Górna`, `Dolna`) starting the rest, the rest starting with a letter or digit, the
  town's brackets closed (`Kemnitz (OL) Lindel`), no lone dash in it, not starting with a
  junction or street word (`Abzweig`, `Am`), not a lone `Bad` or `Kurort`, and not ending like a
  street (`…straße`). The place ID keeps the feed's name.
- **Where**: `crates/jr-geo/src/towns.rs` (`TownPositions::czech_name`, shared with OVL-R141),
  `crates/jr-overlay/src/through_run/add.rs` (`add_stops`).
- **Why**: the VVO part of DELFI writes `Dippoldiswalde Busbahnhof` and its Bavarian part
  `Furth im Wald, Bayplatz`, where the national timetable writes `Dresden,Hbf`. The gazetteer lacks
  many villages and gives some towns no position. On all of DELFI's stops near the border the
  three tiers write the comma into about 5,600 of the 6,900 names that lack it; a sample of each
  tier read right, and the word lists hold what the samples read wrong.
- **Constants**: `town_comma = { town_metres = 15000, neighbour_metres = 5000 }`
  (`policy/overlay/through-runs.toml`): Possendorf's and Bannewitz's stops lie within 2 km of
  their gazetteer points, a town of the same name elsewhere far further; Obercarsdorf's two
  stops 600 m apart. The word lists in `data/names/town_comma.toml`.
- **Diagnostic**: none.
- **Pinned by**: `thru_r009_r010_foreign_names_take_the_town_comma_and_both_parts_show_the_destination`,
  `a_gazetteer_town_takes_the_comma_the_longest_first`,
  `a_comma_the_name_has_loses_its_spaces`,
  `the_end_of_a_gazetteer_name_nearby_is_a_town`,
  `leading_words_another_stop_nearby_shares_are_a_town`,
  `the_cut_never_falls_where_the_word_lists_forbid`.

#### THRU-R010 Both parts at the join show the bus's destination

- **What**: every added leg's headsign is the published name (R009) of its last stop, and towards
  the foreign side the national part takes the headsign of the leg at the join. Towards home,
  the leg at the join takes the national trip's headsign instead. The feed's headsigns are not
  used.
- **Where**: `crates/jr-overlay/src/through_run/add.rs` (`add`, `destination`).
- **Why**: the national part kept the whole line's end (`Dresden,Hbf`) where the bus ends at
  Ammonstraße or Pirnaischer Platz, and the leg towards home showed the join (`Altenberg
  Bahnhof`): neither said where a rider on that bus goes. The feed's own headsigns are written
  as its stop names, without the town comma.
- **Constants**: none.
- **Diagnostic**: none.
- **Pinned by**: `thru_r009_r010_foreign_names_take_the_town_comma_and_both_parts_show_the_destination`.
