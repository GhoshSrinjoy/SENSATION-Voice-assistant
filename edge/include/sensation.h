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
/* Up to 1024 bytes. Returns 0 and a NUL-terminated proposal on success. */
int32_t sensation_route(Sensation *, const uint8_t *text, size_t len, SensationProposal *out);
/* Same monotonic clock for both times. Pass 0..64 normalized boxes and a separate
   output array of at least len tracks. Arrays may be NULL for an empty frame.
   Returns the number of current observations. Only read outputs on success.
   -1 invalid, -2 stale, -3 future, -4 duplicate or out of order, -5 internal failure. */
int32_t sensation_track(Sensation *, uint64_t now_ms, uint64_t captured_ms,
                        const SensationDetection *input, size_t len, SensationTrack *out);
#ifdef __cplusplus
}
#endif
#endif
