#ifndef SENSATION_H
#define SENSATION_H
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
   camera_m about how many metres the camera is above the ground (1.3 on the chest). The distances correct it. */
typedef struct SensationScene SensationScene;
/* level: 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near. degrees: 0 ahead, negative left.
   metres is measured if there are distances, else estimated from the usual size. seconds counts until contact.
   Both are not a number if they are unknown. */
typedef struct {
  uint64_t id; uint32_t class_id; uint32_t level; float degrees; float metres; float seconds;
} SensationSeen;
/* What stands in the way. id is the track that it belongs to, 0 if nobody has a name for it. known is 0 if nobody knows
   where the ground is: then nobody knows what is ahead, and that does not mean that nothing is there. metres is not a number if
   nothing is within 12 metres, seconds unless it comes closer. x and y: where it is in the picture, from 0 to 1. */
typedef struct {
  uint64_t id; uint32_t known; uint32_t level; float degrees; float metres; float seconds; float x; float y;
} SensationAhead;
/* aspect: height of a picture divided by its width. off: how far all distances of a picture are usually wrong together, as
   a part of them. That is 0.12 for the model that belongs to this engine, 0.02 for a sensor that measures with light, and
   infinite if nobody knows their unit. Then only a visible ground gives it. */
SensationScene *sensation_scene_open(float view_degrees, float aspect, float camera_m, float off);
void sensation_scene_close(SensationScene *);
void sensation_scene_reset(SensationScene *); /* after a change of the camera or the clock */
/* group: 0 quiet, 1 obstacle, 2 person or animal, 3 vehicle, 4 landmark,
 * 5 worn by people and only said when somebody looks for it. Usual size in metres, 0 if it differs. What is lower than
 * 0.25, such as a crosswalk with 0.01, is never the name of something in the way. Walls look like a bus or a train, so a
 * vehicle of 2.5 or more needs a confidence of 0.7 for its name in a warning, unless it drives. */
int32_t sensation_scene_class(SensationScene *, uint32_t class_id, const uint8_t *name, size_t len,
                              uint32_t group, float width_m, float height_m);
/* Which way was up when the picture was made, as the device feels it: x to the right in the picture, y down and z ahead, in
   any unit. So the ground is known too while something hides it. Belongs before sensation_scene_depth. Leave it out if
   nobody knows. */
void sensation_scene_up(SensationScene *, uint64_t captured_ms, float x, float y, float z);
/* A picture of distances for the newest picture: width * height numbers, line by line, in metres, from a model or a sensor.
   The ground in it makes them better. 0 or not a number means not measured, and if that is a third of the view ahead, nobody knows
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
/* ---- Things and detectors ---- */
/* What the label of a detector means for somebody who walks, such as "Sports Car": group and usual size as in
   sensation_scene_class, and the spoken name with a final NUL. Returns the length of the name. */
typedef struct { uint32_t group; float width_m; float height_m; } SensationThing;
int32_t sensation_thing(const uint8_t *label, size_t len, SensationThing *out, char *name, size_t room);
/* What to say to a question that no camera and no model may answer: is the way free, what does the light show, is a car
   coming? Returns the length of the answer, or 0 if the question is about something else. Ask this before any model. */
int32_t sensation_cannot(const uint8_t *text, size_t len, char *out, size_t room);
/* The names of a public detector in the order of its numbers, one in each line: coco or objects365. Returns the length of
   the whole list and writes as much as fits with a final NUL, or -1 for an unknown one. */
int32_t sensation_labels(const uint8_t *name, size_t len, char *out, size_t room);
/* Reads what detectors like DETR, RT-DETR and D-FINE return. labels: one name in each line, in the order of their numbers.
   minimum: how sure it has to be, from 0 to 1. limits: lines with a name, a tab and a number for names that need more. */
typedef struct SensationFinder SensationFinder;
SensationFinder *sensation_finder_open(const uint8_t *labels, size_t len, float minimum, const uint8_t *limits, size_t limits_len);
void sensation_finder_close(SensationFinder *);
/* scores: a line of numbers before the logistic function for every guess, one for each label. boxes: middle, width and
   height from 0 to 1 for every guess. Fills at most 64 boxes and returns their number. None means that nothing was
   recognized. It never means that the way is free. */
int32_t sensation_finder_find(SensationFinder *, const float *scores, const float *boxes, uint32_t guesses, SensationDetection *out);

/* Which way of running a model is the right one now? Graphics get busy or hot, and a driver can fail. ms: what a picture
   took with each way that gave correct results on this device, and the first one is used now. As long as it needs less
   than enough_ms, nothing changes. Pass the time of every picture to sensation_ways_took: it returns the number of a way
   that is better now, or -1. Open that one while the present one goes on, and then call sensation_ways_went. If the
   present one fails, sensation_ways_failed returns the best other one, or -1. */
typedef struct SensationWays SensationWays;
SensationWays *sensation_ways_open(const float *ms, uint32_t count, float enough_ms);
void sensation_ways_close(SensationWays *);
int32_t sensation_ways_took(SensationWays *, float ms, uint64_t now_ms);
int32_t sensation_ways_failed(SensationWays *, uint64_t now_ms);
int32_t sensation_ways_went(SensationWays *, uint32_t to, uint64_t now_ms);

/* ---- One picture after the other ----
   Does everything between your models and the sentences: tracks, old pictures, upright pictures, slow devices. For every
   picture: begin, distances if you measure them, names if begin asks for them, update, then say. */
typedef struct SensationLook SensationLook;
/* labels: one name in each line, or none if there is no detector. measures: 1 if distances come, because only they give
   warnings. view_degrees: what the camera sees along the longer side of its pictures. For the rest see
   sensation_scene_open. */
SensationLook *sensation_look_open(const uint8_t *labels, size_t len, int32_t measures, float view_degrees, float camera_m, float off);
void sensation_look_close(SensationLook *);
/* 0 leave this picture out, because it is older than the last one, 1 only its distances are needed, 2 also names. Use the
   time that is in captured_ms afterwards for the rest. */
int32_t sensation_look_begin(SensationLook *, uint64_t *captured_ms, uint32_t width, uint32_t height);
void sensation_look_up(SensationLook *, uint64_t captured_ms, float x, float y, float z); /* as sensation_scene_up */
int32_t sensation_look_distances(SensationLook *, uint64_t captured_ms, const float *depth, size_t len, uint32_t width, uint32_t height);
/* begin_ms and end_ms: when the detector began and ended, because names get at most a third of the time. */
int32_t sensation_look_names(SensationLook *, uint64_t captured_ms, double begin_ms, double end_ms, const SensationDetection *boxes, size_t len);
/* out has room for 64 entries. Returns their number. */
int32_t sensation_look_update(SensationLook *, uint64_t now_ms, SensationSeen *out);
int32_t sensation_look_say(SensationLook *, uint64_t now_ms, int32_t speaking, SensationSeen *about); /* as sensation_scene_say */
int32_t sensation_look_ahead(SensationLook *, SensationAhead *out); /* 1 if it is known what is ahead */
int32_t sensation_look_describe(SensationLook *);
int32_t sensation_look_for(SensationLook *, const uint8_t *name, size_t len); /* 1 if it knows the name. An empty one ends it */
uint32_t sensation_look_dropped(const SensationLook *); /* pictures whose names came too late */
const uint8_t *sensation_look_text(const SensationLook *, size_t *len);

/* ---- Everything together ----
   Decides what is said and what comes first: camera, map, answers and problems. It has no clock, no thread and no device.
   You pass milliseconds of one clock that never goes back, feed pictures, positions and questions, let the voice of your
   device carry out what sensation_navigator_order returns, and show what sensation_navigator_event returns.
   After every call that takes now_ms, ask for both until they return 0. */
typedef struct SensationNavigator SensationNavigator;
/* flags: 1 there is a camera, 2 calm, 4 ways without steps, 8 there is a model that answers questions about a picture, 16 no
   program around it carries out other commands, such as an alarm, so somebody hears that this does not work. */
SensationNavigator *sensation_navigator_open(uint32_t flags);
void sensation_navigator_close(SensationNavigator *);
/* Takes over a guide with its map, or none. Do not use or close it any more. sensation_navigator_guide lends it. */
int32_t sensation_navigator_map(SensationNavigator *, SensationGuide *);
SensationGuide *sensation_navigator_guide(SensationNavigator *);
SensationLook *sensation_navigator_look(SensationNavigator *); /* after sensation_navigator_camera, for the pictures */
/* Places that somebody has named. Not a number for both forgets one. sensation_navigator_places counts the changes and
   leaves the places in the text, one in each line as name, lat and lon with tabs: save them when the number changes. */
int32_t sensation_navigator_place(SensationNavigator *, const uint8_t *name, size_t len, double lat, double lon);
int32_t sensation_navigator_places(SensationNavigator *);

/* 1 the voice speaks, 0 it is silent, -1 there is none. Belongs before every call that takes now_ms. */
int32_t sensation_navigator_speaks(SensationNavigator *, int32_t busy);
int32_t sensation_navigator_voice_fails(SensationNavigator *, const uint8_t *why, size_t len); /* empty: it works again */
/* 1 if a sentence waits. Then sensation_navigator_tick belongs about twenty times in a second, otherwise at least twice.
   Not on the thread of the camera: if a model hangs, only this can say so. */
int32_t sensation_navigator_waits(const SensationNavigator *);
int32_t sensation_navigator_tick(SensationNavigator *, uint64_t now_ms);
/* 0 nothing, 1 be quiet now, 2 speak what is in the text. */
int32_t sensation_navigator_order(SensationNavigator *);
/* kind: 0 camera, 1 map, 2 answer, 3 status, 4 problem. level: 0 for a screen only, 1 worth knowing, 2 important, 3 a
   warning. degrees: negative is left, not a number if there is none. pattern: milliseconds on, off, on, ... for vibration,
   0 after the last one. The text has the fields detail, tool, argument, status and sentence, separated by tabs. With a
   tool it is a command that the navigator does not carry out, such as an alarm. */
typedef struct { uint32_t kind; uint32_t level; float degrees; uint32_t pattern[5]; } SensationEvent;
int32_t sensation_navigator_event(SensationNavigator *, SensationEvent *out); /* 1 there was one, 0 none */

int32_t sensation_navigator_fix(SensationNavigator *, const SensationFix *, uint64_t now_ms);
/* Instead of it, about twice in a second: a position or NULL, and why there is none. It then also tells if the position is
   lost. over is 1 after the end of a recorded walk. */
int32_t sensation_navigator_received(SensationNavigator *, const SensationFix *, const uint8_t *problem, size_t len, int32_t over, uint64_t now_ms);

/* The models are ready. As sensation_look_open, and usual_ms is what a picture needs on this device, 0 if unknown. */
int32_t sensation_navigator_camera(SensationNavigator *, const uint8_t *labels, size_t len, int32_t measures, float view_degrees, float camera_m, float off, double usual_ms);
/* For every picture: watch before you wait for it, then no_picture after half a second without one, or picture, everything
   of sensation_look until update, and looked. blind is 1 if sensation_view says that the lens is covered. */
int32_t sensation_navigator_watch(SensationNavigator *, uint64_t now_ms);
int32_t sensation_navigator_no_picture(SensationNavigator *, const uint8_t *problem, size_t len, uint64_t now_ms);
int32_t sensation_navigator_picture(SensationNavigator *, uint64_t now_ms);
int32_t sensation_navigator_looked(SensationNavigator *, uint64_t captured_ms, int32_t blind, uint64_t now_ms);
/* A part has failed and will be started again, 0 camera, 1 position. Some times in every second until then. */
int32_t sensation_navigator_stopped(SensationNavigator *, uint32_t part, const uint8_t *why, size_t len, uint64_t now_ms);
/* About twice in a minute, if there is a battery. It tells in time that it gets empty, and answers questions about it. */
int32_t sensation_navigator_battery(SensationNavigator *, uint32_t percent, int32_t charging, uint64_t now_ms);

/* A question or a wish in English or German. local_seconds: the clock on the wall as seconds since 1970. The answer is in
   out and in the text, and it also arrives as an event. 1 means that the model for pictures has to answer with the newest
   picture: the sentence is the question, empty for a description, and the detail is "read" if it has to read a text.
   Pass its answer to sensation_navigator_answered, or why it has failed. */
int32_t sensation_navigator_ask(SensationNavigator *, const uint8_t *words, size_t len, int64_t local_seconds, uint64_t now_ms, SensationEvent *out);
int32_t sensation_navigator_answered(SensationNavigator *, const uint8_t *words, size_t len, int32_t failed, uint64_t now_ms, SensationEvent *out);
/* warns: could it warn right now? latency: from a picture to its sentence, usual and at most in 95 of 100 pictures.
   The text has what the camera looks for, a tab and how far it is to the place that somebody goes to. */
typedef struct {
  uint64_t pictures; uint32_t too_old; uint32_t warns; uint32_t latency_ms; uint32_t latency_95_ms; uint32_t position; uint32_t going;
} SensationState;
int32_t sensation_navigator_state(SensationNavigator *, uint64_t now_ms, SensationState *out);
const uint8_t *sensation_navigator_text(const SensationNavigator *, size_t *len);
#ifdef __cplusplus
}
#endif
#endif
