#ifndef SENSATION_EDGE_H
#define SENSATION_EDGE_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct Sensation Sensation;
typedef struct { uint32_t class_id; float confidence; float xyxy[4]; } SensationDetection;
typedef struct { uint64_t id; SensationDetection observation; float velocity[2]; uint32_t observations; } SensationTrack;
typedef struct { char tool[32]; char status[16]; char argument[1025]; } SensationProposal;

/* One owner per handle. Calls must be serialized. Strings are UTF-8.
   Pass NULL,0 for bundled models, 0 to detect available RAM, and 1..120 fps.
   Failure returns NULL. Close each successful handle exactly once. */
Sensation *sensation_open(const uint8_t *dir, size_t len, uint64_t ram_mib, uint32_t fps);
void sensation_close(Sensation *);
uint32_t sensation_profile(const Sensation *); /* 1 compact, 2 standard */
uint32_t sensation_width(const Sensation *);   /* next suggested input width */
void sensation_reset(Sensation *);             /* reset tracking after changing streams */
/* Up to 1024 bytes. Returns 0 and a NUL-terminated proposal on success. Requests for places give the tools goto and
   find with the place as argument (an empty one means the last place, home and start are saved ones), remember,
   forget, places, far and leave. */
int32_t sensation_route(Sensation *, const uint8_t *text, size_t len, SensationProposal *out);
/* Same monotonic clock for both times. Pass 0..64 normalized boxes and a separate
   output array of at least len tracks. Arrays may be NULL for an empty frame.
   Returns the number of current observations. Only read outputs on success.
   -1 invalid, -2 stale, -3 future, -4 duplicate or out of order, -5 internal failure. */
int32_t sensation_track(Sensation *, uint64_t now_ms, uint64_t captured_ms,
                        const SensationDetection *input, size_t len, SensationTrack *out);
/* For devices that need more than 150 ms for a picture. Raises the age limit of frames to twice and the memory of
   tracks to three times this duration, up to 1500 ms. Warnings come later then, so tell the user. */
void sensation_pace(Sensation *, uint32_t ms_per_frame);
uint64_t sensation_free_mib(void); /* memory that is free now, 0 if unknown */

/* ---- Walking guide on an offline map ----
   Says what the map expects ahead. It never says that a way is free or that somebody can cross.
   Every handle in this file belongs to one owner, and calls with it must be serialized. */
typedef struct SensationGuide SensationGuide;
/* accuracy_m is how far the position may be off, seconds counts from any moment and never backwards. */
typedef struct { double lat; double lon; float accuracy_m; double seconds; } SensationFix;
/* On failure returns NULL and writes a NUL-terminated reason to error. */
SensationGuide *sensation_guide_open(const uint8_t *path, size_t len, char *error, size_t room);
void sensation_guide_close(SensationGuide *);
/* One position per second is right. Returns the number of news, -1 for an invalid position. The text then has one
   line per news with the fields kind, metres, look, places, degrees and sentence, separated by tabs.
   kind: crossing steps rails stop bollard gate barrier lift junction works street position,
   and on the way to a place also turn route arrival
   look: crossing or steps if a camera could confirm it. places: "lat,lon lat,lon".
   degrees: where to turn on the way to a place, negative is left. Fields can be empty. */
int32_t sensation_guide_update(SensationGuide *, const SensationFix *);
/* Direction of the compass in degrees from north. Counts while somebody stands. */
void sensation_guide_facing(SensationGuide *, float degrees);
/* 1 where am I, 2 what comes next, 3 what is around me, 4 region and date of the map,
   5 "1<tab>0" if a crossing is close ahead and no steps, 6 how far is the place that I go to,
   7 the points of the way there as "lat,lon lat,lon", 8 its turns, one in each line as metres from the start, a tab
   and what to do. Returns 0 and leaves the answer in the text. */
int32_t sensation_guide_ask(SensationGuide *, uint32_t question);
/* Places for a kind ("pharmacy"), a name or an address, in English or German, at most `most` and at most 50.
   Returns their number, or -2 with a reason in the text. The text has one line per place with the fields title, name,
   what, metres, direction, lat, lon, street, "1" if the point is an entrance and "0" if only a part of the words fits or
   the name is written differently, separated by tabs. The title is how it is said, and the name can be empty.
   Needs a position first. */
int32_t sensation_guide_find(SensationGuide *, const uint8_t *words, size_t len, uint32_t most);
/* Plans the way to a point. The next updates then also bring turn, route and arrival. The name is for the sentences,
   the street helps to come from the right side, and both can be empty. flags: 1 without steps, 2 it is an entrance.
   Returns 0 with a summary in the text, or -2 with a reason. It is what the map suggests, not a promise. */
int32_t sensation_guide_go(SensationGuide *, double lat, double lon, const uint8_t *name, size_t name_len,
                           const uint8_t *street, size_t street_len, uint32_t flags);
void sensation_guide_leave(SensationGuide *); /* ends the way to a place */
/* UTF-8 without a final NUL, valid until the next call with this handle. */
const uint8_t *sensation_guide_text(const SensationGuide *, size_t *len);
/* Turns a file of OpenStreetMap (.osm.pbf) into a map. progress may be NULL and is called on this thread.
   result gets what is in the map or the reason. 0 done, -1 invalid, -6 not part of this build, -7 failed. */
int32_t sensation_map_import(const uint8_t *from, size_t from_len, const uint8_t *to, size_t to_len,
                             const uint8_t *region, size_t region_len,
                             void (*progress)(const uint8_t *text, size_t len, void *user), void *user,
                             char *result, size_t room);

/* ---- Positions ----
   source: com3, /dev/ttyACM0, gpsd, gpsd:host, tcp:host:port, udp:port, windows or auto. */
typedef struct SensationPlace SensationPlace;
SensationPlace *sensation_place_open(const uint8_t *source, size_t len);
void sensation_place_close(SensationPlace *);
/* Waits for the newest position. 1 position, 0 none yet, -1 invalid, -7 problem with its reason in the text.
   After a problem the receiver tries again every three seconds. */
int32_t sensation_place_next(SensationPlace *, uint32_t wait_ms, SensationFix *out);
const uint8_t *sensation_place_text(const SensationPlace *, size_t *len);
/* Reads a recorded track (GPX). Returns the number of its positions and fills at most room of them. */
int64_t sensation_gpx(const uint8_t *data, size_t len, SensationFix *out, size_t room);

/* ---- What the camera sees ----
   view_degrees is what the camera sees from left to right, aspect the height of a picture divided by its width,
   camera_m how many metres the camera is above the street (about 1.4 on the chest). */
typedef struct SensationScene SensationScene;
/* level: 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near. degrees: 0 ahead, negative left.
   metres is measured if there are distances, else estimated from the usual size. seconds counts until contact.
   Both are not a number if they are unknown. */
typedef struct {
  uint64_t id; uint32_t class_id; uint32_t level; float degrees; float metres; float seconds;
} SensationSeen;
/* What stands in the way. id is the track that it belongs to, 0 if nobody has a name for it. known is 0 if no street is
   visible: then nobody knows what is ahead, and that does not mean that nothing is there. metres is not a number if
   nothing is within 12 metres, seconds unless it comes closer. x and y: where it is in the picture, from 0 to 1. */
typedef struct {
  uint64_t id; uint32_t known; uint32_t level; float degrees; float metres; float seconds; float x; float y;
} SensationAhead;
/* aspect: height of a picture divided by its width. camera_m: how high the camera is above the street. street: what your
   distances usually say about a level street one picture height below the horizon, or 0 if you do not know it. It keeps a
   wall from being taken for the street. */
SensationScene *sensation_scene_open(float view_degrees, float aspect, float camera_m, float street);
void sensation_scene_close(SensationScene *);
void sensation_scene_reset(SensationScene *); /* after a change of the camera or the clock */
/* group: 0 quiet, 1 obstacle, 2 person or animal, 3 vehicle, 4 landmark,
 * 5 worn by people and only said when somebody looks for it. Usual size in metres, 0 if it differs. What is lower than
 * 0.25, such as a crosswalk with 0.01, is never the name of something in the way. Walls look like a bus or a train, so a
 * vehicle of 2.5 or more needs a confidence of 0.7 for its name in a warning, unless it drives. */
int32_t sensation_scene_class(SensationScene *, uint32_t class_id, const uint8_t *name, size_t len,
                              uint32_t group, float width_m, float height_m);
/* A picture of distances for the newest picture: width * height numbers, line by line, about in metres, from a model or a
   sensor. The street in it gives the exact scale, so all of them may be up to three times too near or ten times too far,
   but divide millimetres by 1000. 0 or not a number means not measured, and if that is a third of the view ahead, nobody knows
   what is there. Infinite means that it is farther away than the sensor can see. Belongs before sensation_scene_update for the same picture. Only distances give
   warnings: without them, sensation_scene_say names things and never gets beyond level 1. */
int32_t sensation_scene_depth(SensationScene *, uint64_t captured_ms, const float *depth, size_t len,
                              uint32_t width, uint32_t height);
/* The most urgent thing in the way, after sensation_scene_update. */
int32_t sensation_scene_ahead(const SensationScene *, SensationAhead *out);
/* Takes the output of sensation_track. Returns the number of entries in out. */
int32_t sensation_scene_update(SensationScene *, uint64_t now_ms, const SensationTrack *tracks, size_t len, SensationSeen *out);
/* The one sentence worth saying now. Returns its level 1 to 3 and leaves it in the text, or 0 for silence.
   speaking is the level of the sentence that is being spoken, 0 for silence: only something more important interrupts it.
   about may be NULL and gets what the sentence is about: class_id is 0xffffffff if nobody has a name for it, and degrees is
   not a number if it is not visible any more. */
int32_t sensation_scene_say(SensationScene *, uint64_t now_ms, int32_t speaking, SensationSeen *about);
int32_t sensation_scene_describe(SensationScene *);                /* everything in the newest picture */
void sensation_scene_look_for(SensationScene *, int64_t class_id); /* lead to this class, negative to give up */
const uint8_t *sensation_scene_text(const SensationScene *, size_t *len);

/* ---- Pictures ---- */
/* Does a picture with 1, 3 or 4 bytes for a point show anything? Average brightness from 0 to 1 and its differences.
   Below 0.03 light or 0.012 contrast the lens is dark or covered: tell the user, because silence sounds like safety. */
typedef struct { float light; float contrast; } SensationView;
int32_t sensation_view(const uint8_t *pixels, size_t len, uint32_t width, uint32_t height, uint32_t stride,
                       uint32_t channels, SensationView *out);
/* For a detector or a model for distances:
   Changes the size without losing thin things and writes red, green and blue one after the other as
   (value / 255 - mean) / spread. bgr is 1 if blue comes first. out has room for 3 * out_width * out_height numbers. */
int32_t sensation_prepare(const uint8_t *pixels, size_t len, uint32_t width, uint32_t height, uint32_t stride,
                          uint32_t channels, int32_t bgr, const float mean[3], const float spread[3],
                          float *out, uint32_t out_width, uint32_t out_height);
#ifdef __cplusplus
}
#endif
#endif
