# How well and how fast

**How far away things are.** The program measures with one camera and a small model that was trained for this project. The first test are 357 pictures of 107 flats from [ARKitScenes](https://github.com/apple/ARKitScenes), which a laser scanner has measured as well. The training never saw them. The engine got them like the pictures of a phone, together with the direction that is up. How far away is the nearest thing in the way?

| Distances from | Knows the way | Right within 25% | Usually wrong by | Usual factor |
|---|---:|---:|---:|---:|
| this version | 218 of 219 | 60% | 14 cm | 1.06 |
| version 2.1 | 80 of 220 | 4% | 153 cm | 2.60 |
| the laser scanner of an iPad | 213 of 219 | 93% | 1 cm | 0.99 |

Something was closer than 1.5 meters in 171 of them, and this version found 169 of these. Shelves, chairs, doors and other things with a name were usually 1.3 meters away, and their distances were wrong by 17 cm, 73% of them by less than a quarter. A bare wall that fills the whole picture shows nothing to measure with. Then the model can only guess, but it does say that something is there.

These are single points between 0.4 and 6 meters away, without any help from the ground. Nobody used these pictures for the training either:

| Pictures of | From | Pictures | Right within 25% | Usually wrong by |
|---|---|---:|---:|---:|
| flats | [ARKitScenes](https://github.com/apple/ARKitScenes) | 353 | 65% | 14% |
| rooms | [NYU Depth V2](https://cs.nyu.edu/~fergus/datasets/nyu_depth_v2.html) | 654 | 84% | 9% |
| halls and offices | [DIODE](https://diode-dataset.org) | 311 | 34% | 29% |
| buildings and parks | [DIODE](https://diode-dataset.org) | 399 | 18% | 39% |
| walks | [SANPO](https://github.com/google-research-datasets/sanpo_dataset) | 462 | 74% | 11% |

The model does not know the lens, so the program has to. With an angle that is 30% too small everything seems to be one and a half times as far away, and with 30% too much a third nearer. In the streets below there were 4.2 urgent warnings in a minute with the one and 9.9 with the other, instead of 7.1. The app takes the angle from the lens that has made the picture, because many phones have more than one.

Two kinds of places are the weak spots. In halls and big offices everything seems a quarter nearer than it is, so a warning comes too early. Between buildings and in parks, single points were usually wrong by more than a third, and more often too far away than too near, so a warning can come late there. Along streets, as in the walks of the last row, it is much better.

**Warning of what is in the way.** This was checked with the option standard and recorded walks from eight towns, because nobody should try it with their own head first.

| Something came closer than 2.5 meters in the way | 18 times | At random moments it would be |
|---|---:|---:|
| said in time, usually 2.6 seconds before | 16 (89%) | 10 |
| with an urgent warning | 15 (83%) | 8 |

In time means from 4 seconds before that moment until half a second after it. Only moments with a view of the ground were counted. Version 2.1 said 14 of these 18 in time, when nobody had seen the recordings before. The rules have been changed since then with their help, so for this version they are not a test with new streets any more. The model for distances never saw them.

There were 7 urgent warnings in a minute in these busy streets. A much bigger model for distances, which no phone could run, measured the same pictures: 152 of the 156 warnings were about something that it saw in the way as well, and two about something farther away. For the last two it had no answer. But this model has taught the small one, so both can make the same mistake. On a walk through the snow of Nuuk, where the camera looks into the sky and signs were drawn into the video, 5 of 17 warnings were about nothing. So this is a first check and no proof of safety. Nobody has walked there with it.

**Whoever comes fast** was only tried in simulated streets. A runner or a cyclist who comes closer with 5 meters a second is announced 1.8 seconds before, with only three pictures a second 0.8 seconds before. The detector has to recognize a person or a vehicle for that. A car with 10 meters a second, which is 36 km/h, is announced only 0.8 seconds before, and what comes from the side not before it is in front of you. So none of this helps you to cross a street. What the detector does not know at all and what is faster than 4.5 meters a second is announced half a second before or later, because it looks like a wall that slides by while the camera turns.

A slow device misses more. These are all 47 encounters in 56 minutes:

| Time for a picture | 60 ms | 200 ms | 330 ms | 500 ms |
|---|---:|---:|---:|---:|
| Said in time | 94% | 94% | 79% | 72% |
| At random moments | 63% | 53% | 52% | 48% |

**When a device gets slower on the way.** The setup keeps a second correct way to run each model if there is one that is fast enough, for example the main processor. The program goes on with it as soon as the first one gets much slower or fails. These are the same 47 encounters with simulated times. The change begins 15 seconds after the start of each recording:

| What happens | Time for a picture | Said in time without a second way | With it |
|---|---|---:|---:|
| another program needs the graphics processor | 18, then 550 ms | 77% | 94% |
| nearly nothing is left of the graphics processor | 18, then 1,000 ms | 21% | 91% |
| the whole device gets three times slower | 160, then 480 ms | 85% | 89% |
| the graphics processor gets four times slower, the main processor by a third | 90, then 360 ms | 89% | 91% |
| nothing | 18 ms | 94% | 94% |

**When a device is too slow for both models,** the setup leaves out the names and keeps the distances, because only they give warnings. The same 47 encounters with simulated times, 300 ms for the distances and 420 ms for the names:

| What runs | Said in time | At random moments | With an urgent warning |
|---|---:|---:|---:|
| only the distances | 81% | 50% | 77% |
| both | 70% | 40% | 60% |
| only the names | 15% | 18% | 0% |

**Held upright.** A phone around the neck sees a high and narrow picture. So the same recordings were played again as upright cutouts from their middle, with the models of the option standard and the 200 ms that a phone may need for a picture:

| Picture | Said in time | At random moments | Urgent warnings in a minute |
|---|---:|---:|---:|
| wide, as it was recorded | 42 of 47 | 25 | 6.2 |
| upright cutout | 42 of 47 | 27 | 6.0 |

In a crowded hall with tables it warned 26 times in a minute, which is too much to listen to, and at night with a shaking camera it does not work well either. In a narrow lane between two rows of houses it warned 4 times in a minute while the camera looked along the lane, and up to 10 times when it looked more to one side, because then the wall is ahead of it. What is lower than about 25 centimeters, such as a kerb, a hole or a step, gives no warning at all: that remains the work of the cane.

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

**Speed**, measured on a PC with a Core i7-13700K and a GeForce RTX 3090, while other programs used up to a quarter of the processor. The time counts from the picture of the camera to the decision what to say, with distances and names.

| Way | Model and input | Median | 95% of the pictures |
|---|---|---:|---:|
| NVIDIA graphics | medium, 640 | 21 ms | 52 ms |
| any graphics processor (WebGPU) | small, 512 | 31 ms | 56 ms |
| processor, 4 threads (OpenVINO) | small, 512 | 59 ms | 62 ms |
| processor, 4 threads (OpenVINO) | nano, 416 | 24 ms | 28 ms |
| processor, 4 threads | nano, 416 | 36 ms | 38 ms |
| processor, 2 threads | nano, 416 | 50 ms | 51 ms |

The new model for distances is one reason for that: with 4 threads it takes 10 ms instead of 95.

These are other machines, as the setup measured them. They are virtual computers in data centers without a graphics card, and only the Apple M1 can use its graphics. The option was edge.

| Machine | Model and input | Names | Distances | Together |
|---|---|---:|---:|---:|
| AMD EPYC 9V45, 2 cores, Windows | nano, 512 | 49 ms | 20 ms | 68 ms |
| Apple M1, macOS | nano, 640 | 68 ms | 18 ms | 86 ms |
| ARM, 4 cores, Linux | nano, 416 | 52 ms | 43 ms | 95 ms |
| ARM, 4 cores, Windows | nano, 416 | 58 ms | 46 ms | 103 ms |
| AMD EPYC 7763, 2 cores, Linux | nano, 416 | 66 ms | 46 ms | 111 ms |
| Intel Core i7-8700B, 4 cores, macOS | nano, 416 | 101 ms | 43 ms | 144 ms |

With version 2.1 the distances alone took 325 to 962 ms on the last four of them, which was too slow for all warnings. Now two processor cores are enough.

The package was tried by hand on Windows 11 and on Ubuntu 24.04, both with x86 processors. Every change is also installed, set up and tested automatically on Linux, Windows and macOS, each with x86 and ARM processors, and the same picture gives the same sentences there. This version of the app was only tried on virtual phones with Android 8, 9 and 16. They use the processor of the PC from above, so their speed says nothing about a real phone, and the app measures every phone at its first start. Nobody has walked a street with it yet. `--calm` leaves out everything from the camera that is not a warning.
