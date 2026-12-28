# How well and how fast

**Warning of what is in the way.** This was checked with the option standard and recorded walks from eight towns, because nobody should try it with their own head first. 23 minutes of them were left untouched until the rules were fixed.

| Something came closer than 2.5 meters in the way | 18 times | At random moments it would be |
|---|---:|---:|
| said in time, usually 2.3 seconds before | 14 (78%) | 9 |
| with an urgent warning | 11 (61%) | 6 |

In time means from 4 seconds before that moment until half a second after it. Only moments with a view of the ground were counted. Without it nobody knows the distances, and that was so in 7% of the time, on single walks in a third of it.

There were 5 urgent warnings in a minute in these busy streets. About 84% of them were about something that really was in the way, and 9% about nothing. The rest was unclear, mostly people who walk ahead at the same speed. All of this was judged with a second, finer measurement of distances and by looking at the pictures, not by somebody who walked there. So this is a first check and no proof of safety.

Some rules are better since then. An urgent sentence interrupts a less urgent one, "something" is not said again where a person was just named, what hides the ground is a warning, whoever comes fast is announced from farther away, and walls are hardly ever called a bus or a train any more. With them it is 15 of 18 on the same recordings, with 5.4 urgent warnings in a minute. But those recordings are not untouched any more. In 56 minutes of all recordings, 55 of 62 names in the warnings were right, apart from people and cars. With the option edge it was about three of four.

**Whoever comes fast** was only tried in simulated streets. A runner or a cyclist who comes closer with 5 meters a second is announced 1.8 seconds before, with only three pictures a second 0.8 seconds before. The detector has to recognize a person or a vehicle for that. A car with 10 meters a second, which is 36 km/h, is announced only 0.8 seconds before, and what comes from the side not before it is in front of you. So none of this helps you to cross a street. What the detector does not know at all and what is faster than 4.5 meters a second is announced half a second before or later, because it looks like a wall that slides by while the camera turns.

A slow computer misses more. These are all 47 encounters in 56 minutes:

| Time for a picture | 60 ms | 200 ms | 330 ms | 500 ms |
|---|---:|---:|---:|---:|
| Said in time | 91% | 91% | 79% | 70% |

**When a computer gets slower on the way.** The setup keeps a second correct way to run each model if there is one that is fast enough, for example the main processor. The program goes on with it as soon as the first one gets much slower or fails. These are the same 47 encounters with simulated times. The change begins 15 seconds after the start of each recording:

| What happens | Time for a picture | Said in time without a second way | With it |
|---|---|---:|---:|
| another program needs the graphics processor | 18, then 550 ms | 57% | 81% |
| nearly nothing is left of the graphics processor | 18, then 1,000 ms | 17% | 83% |
| the whole device gets three times slower | 160, then 480 ms | 70% | 77% |
| the graphics processor gets four times slower, the main processor by a third | 90, then 360 ms | 81% | 79% |
| nothing | 18 ms | 89% | 89% |

So it helps when only one part is slow, and it does no harm otherwise. Naming things less often or with the smaller model did not help slow computers: over four speeds from 170 to 520 ms, 137 and 136 of 188 encounters were announced in time instead of 133. So the program does neither.

**When a device is too slow for both models,** the setup leaves out the names and keeps the distances, because only they give warnings. The same 47 encounters with simulated times, 420 ms for the distances and 130 ms for the names:

| What runs | Said in time | At random moments | With an urgent warning |
|---|---:|---:|---:|
| only the distances | 60% | 37% | 43% |
| both | 57% | 38% | 40% |
| only the names | 34% | 22% | 0% |

**Held upright.** A phone around the neck sees a high and narrow picture. So the same recordings were played again as upright cutouts from their middle, with the models of the option standard and the 200 ms that a phone may need for a picture:

| Picture | Said in time | At random moments | Urgent warnings in a minute |
|---|---:|---:|---:|
| wide, as it was recorded | 42 of 47 | 21 | 3.7 |
| upright cutout | 41 of 47 | 25 | 4.9 |

The angle of the camera has to be right for that. In five of these streets there were 3.6 urgent warnings a minute with the right angle, 4.6 with one that was 15% too big, 6.6 with 30% too big, and only 1.6 with 30% too small. The app takes the angle from the lens that has made the picture, because many phones have more than one.

It does not work well indoors, where it warned 25 times in a minute, nor at night with a shaking camera. What is lower than about 25 centimeters, such as a kerb, a hole or a step, gives no warning at all: that remains the work of the cane.

**Finding things.** 1,704 street pictures of [Open Images](https://storage.googleapis.com/openimages/web/index.html) with boxes drawn by people. The number is the mean average precision for people, bicycles, motorcycles, cars, buses, trucks, traffic lights, stop signs and hydrants, at an overlap of 0.5.

| Model | Option | Input | Precision |
|---|---|---:|---:|
| medium | full | 640 | 87.8 |
| small | standard | 512 | 85.8 |
| nano | edge | 512 | 77.8 |

**Finding the way.** 450 random pairs of addresses in Bremen, Hamburg and Liechtenstein: it found a way for each one, in 3 milliseconds usually and in 27 at most. For 50 of them in Bremen, an [independent route service](https://routing.openstreetmap.de) for people on foot planned ways of the same length (median 0.99, nine of ten between 0.88 and 1.08). On 99 pieces of recorded walks, each about 600 meters long, it guided to the end 97 times, and twice the map had no way there. The turns were tried with simulated positions that are wrong by 4 meters: "now" came 9 meters before the corner (median, nine of ten between 2 and 16).

**Understanding commands.** Sentences that were not used for training. "Other" counts sentences that got a wrong tool. The rest was answered with a question or left out.

| Test | Sentences | Right | Other |
|---|---:|---:|---:|
| Requests from [CLINC150](https://github.com/clinc/oos-eval), English | 284 | 79.6% | 1.4% |
| Questions of blind people about their pictures, [VizWiz](https://vizwiz.org), English | 2,116 | 71.1% | 3.6% |
| Time, alarms and volume from [MASSIVE](https://github.com/alexa/massive), German | 215 | 55.3% | 7.0% |
| Sentences about something else, English | 5,299 | 86.5% | 13.5% |

On top of that, 249 everyday sentences such as "Where am I?" always work, because they are in a fixed list. So do requests for places: the program knows about 340 ways to begin them and words for 150 kinds of places. One sentence takes about 10 microseconds.

**Speed**, measured on a PC with a Core i7-13700K and a GeForce RTX 3090, while other programs used about a quarter of the processor. The time counts from the picture of the camera to the decision what to say, with distances and names.

| Way | Model and input | Median | 95% of the pictures |
|---|---|---:|---:|
| NVIDIA graphics | medium, 640 | 30 ms | 52 ms |
| any graphics processor (WebGPU) | small, 512 | 47 ms | 66 ms |
| processor, 4 threads (OpenVINO) | small, 512 | 151 ms | 203 ms |
| processor, 4 threads (OpenVINO) | nano, 416 | 135 ms | 153 ms |
| processor, 4 threads | nano, 416 | 175 ms | 230 ms |
| processor, 2 threads | nano, 416 | 281 ms | 324 ms |

These are other machines, as the setup measured them. They are virtual computers in data centers without a graphics card, and only the Apple M1 can use its graphics. The option was edge.

| Machine | Model and input | Names | Distances | Together |
|---|---|---:|---:|---:|
| Apple M1, macOS | nano, 640 | 36 ms | 72 ms | 108 ms |
| ARM, 4 cores, Linux | nano, 416 | 53 ms | 325 ms | 377 ms |
| ARM, 4 cores, Windows | nano, 416 | 52 ms | 343 ms | 395 ms |
| x86, 2 cores, Linux | nano, 416 | 53 ms | 396 ms | 449 ms |
| Intel Core i7-8700B, 4 cores, macOS | nano, 416 | 173 ms | 962 ms | 1,135 ms |

So a computer with only a few processor cores is too slow for all warnings, and the setup says so. Measuring distances takes most of the time.

The package was tried by hand on Windows 11 and on Ubuntu 24.04, both with x86 processors. Every change is also installed, set up and tested automatically on Linux, Windows and macOS, each with x86 and ARM processors, and the same picture gives the same sentences there. The app for Android was only tried on virtual phones with Android 8, 9 and 16. They use the processor of the PC from above, so their speed says nothing about a real phone, and the app measures every phone at its first start. Nobody has walked with any of them yet. `--calm` leaves out everything from the camera that is not a warning.
