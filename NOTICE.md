# Sources and licenses

The code of SENSATION is under the MIT License, see [LICENSE](LICENSE). The models that were trained for this project are under the Apache License 2.0. The text of that license is at the end of [engine/licenses.txt](engine/licenses.txt). What others have made keeps its own license, and this page lists it.

## Sentences for the commands

`training/sentences.tsv` names the source of every sentence in its first column. The two files in `engine/models` were trained on it. They are under the Apache License 2.0, and their [data sheet](https://huggingface.co/Srinjoy99/sensation-commands) tells more.

| Source | Sentences | License | Authors |
|---|---:|---|---|
| massive | 2,794 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | [MASSIVE](https://github.com/alexa/massive), copyright Amazon.com Inc. or its affiliates. Its English part comes from [SLURP](https://github.com/pswietojanski/slurp) by Bastianelli, Vanzo, Swietojanski and Rieser |
| clinc | 1,699 | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) | [CLINC150](https://github.com/clinc/oos-eval) by Larson and others |
| vizwiz | 512 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | Questions of blind people from [VizWiz-VQA](https://vizwiz.org/tasks-and-datasets/vqa/) by Gurari and others |
| generated | 5,063 | MIT License | Written by a language model, not by people, and checked afterwards |
| written | 2,278 | MIT License | Written for this project |

What was changed: every sentence got a label for this program. The German sentences marked `-translated` are machine
translations that were checked and partly corrected. `training/walking.txt` holds further patterns that were written for this project.

## Test picture

`python/sensation/crossing.bin` is a smaller copy of the photograph "[Some Folks Have No Sense](https://www.flickr.com/photos/78428166@N00/4825346691)"
by Tony Alter, [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/). The setup uses it to check whether a
graphics processor finds the same things as the main processor.

## The model for distances

`python/sensation/distance.onnx` was trained for this project. It is part of the package and of the app, and it contains none of the pictures. It is under the Apache License 2.0, like the encoder that it started from, and its [data sheet](https://huggingface.co/Srinjoy99/sensation-distance) tells more.

| What | From | License |
|---|---|---|
| The first weights of its encoder | [MobileNetV4](https://huggingface.co/timm/mobilenetv4_conv_medium.e250_r384_in12k_ft_in1k) by Qin and others, trained by Ross Wightman for timm | Apache License 2.0 |
| The big model that measured the pictures for it | [Depth Anything 3](https://huggingface.co/depth-anything/DA3METRIC-LARGE) by Lin and others. Nothing of it is in the file | Apache License 2.0 |
| 176,820 photographs | [Open Images](https://storage.googleapis.com/openimages/web/index.html) | [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/), as Open Images lists them |
| 23,816 photographs that blind people have taken | [VizWiz](https://vizwiz.org/tasks-and-datasets/vqa/) by Gurari and others | CC BY 4.0 |
| 3,650 pictures of walks with distances from two lenses | [SANPO](https://github.com/google-research-datasets/sanpo_dataset) by Google | CC BY 4.0 |

## What the setup loads

These files are not part of this package. `sensation setup` loads them from their publishers.

| What | From | License |
|---|---|---|
| Names of things | [D-FINE](https://github.com/Peterande/D-FINE) by Peng and others, converted by the ONNX Community | Apache License 2.0 |
| Questions about pictures | [VisionPsy2-850M](https://huggingface.co/qvac/VisionPsy2-850M-GGUF), run by [llama.cpp](https://github.com/ggml-org/llama.cpp) | Apache License 2.0, MIT License |
| Maps | [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors, as files of regions from [Geofabrik](https://download.geofabrik.de) | Open Database License |

`sensation setup desktop` also loads these for speech:

| What | From | License |
|---|---|---|
| Voice | [Kristin](https://brycebeattie.com/files/tts/) by Bryce Beattie for [Piper](https://github.com/rhasspy/piper), made from recordings of [LibriVox](https://librivox.org) | public domain, as the author says |
| Pronunciations | the [word list](https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models) `lexicon-en-us.txt` for sherpa-onnx. It names the CMU Pronouncing Dictionary and a list `en_list` as its sources | not stated for this file |
| Detecting speech | [Silero VAD](https://github.com/snakers4/silero-vad) | MIT License |
| Wake word | [keyword spotting models](https://github.com/pkufool/keyword-spotting-models), trained with GigaSpeech | Apache License 2.0 |
| First recognition | the community model of [Kroko ASR](https://huggingface.co/Banafo/Kroko-ASR) for English by Banafo | CC BY-SA, as its page says, without a version |
| Second recognition | [Parakeet TDT-CTC 110M](https://huggingface.co/nvidia/parakeet-tdt_ctc-110m) by NVIDIA | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

All of them are run by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), Apache License 2.0, which is built into the voice assistant.

## What the engine and the app contain

The engine is made of the parts of other people that are listed in [engine/licenses.txt](engine/licenses.txt), with the texts of their licenses: Apache License 2.0, MIT License and ISC License. `python platforms/licenses.py` writes this list again.

The app for Android also contains these, and shows the texts of all licenses under "About this app":

| What | From | License |
|---|---|---|
| Running the models | [ONNX Runtime](https://onnxruntime.ai) by Microsoft, without its classes for Java | MIT License |
| Camera, and going on while the screen is off | the libraries CameraX and Lifecycle of [AndroidX](https://developer.android.com/jetpack/androidx), and what they need | Apache License 2.0 |
| Language | [Kotlin](https://kotlinlang.org) | Apache License 2.0 |

The files `gradlew`, `gradlew.bat` and `gradle/wrapper` in `platforms/android` start the build of the app. They come from [Gradle](https://gradle.org), Apache License 2.0, and are not part of the app.

## Recorded walks for the checks

The warnings were tried and measured with these videos from Wikimedia Commons. Nothing of them is part of this package. Six seconds of the one from Bramwell, with boxes, distances and sentences drawn on them, are the picture `docs/images/walk.webp` in the repository.

| Video | Author | License |
|---|---|---|
| [London](https://commons.wikimedia.org/wiki/File:Walking_in_LONDON_-_England_(UK)_-_Westminster_to_Piccadilly_Circus_(2019)_-_4K_60fps_(UHD).webm) | POPtravel | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) |
| [Tehran](https://commons.wikimedia.org/wiki/File:Walking_in_City_Centre_of_Tehran_-_Valiasr_Crossroads_to_College_Bridge.webm) | Glimpse of Tehran | CC BY 3.0 |
| [Eskişehir](https://commons.wikimedia.org/wiki/File:Eski%C5%9Fehir_Adalar_District_-_Turkey_Walking_Tour_October_2021_-_4k_UHD_60fps.webm) | Walk or Bike in Cities | CC BY 3.0 |
| [Harbin](https://commons.wikimedia.org/wiki/File:Walking_China,_Harbin_City_Walk,_Exploring_China%27s_Northern_Metropolitan_City,_Central_Street%EF%BC%8C%E5%93%88%E5%B0%94%E6%BB%A8.webm) | Walking China | CC BY 3.0 |
| [Shanghai](https://commons.wikimedia.org/wiki/File:The_Best_City_Walk_in_Shanghai.webm) | Globitap | CC BY 3.0 |
| [Shanghai at night](https://commons.wikimedia.org/wiki/File:Explore_Shanghai%27s_Most_Famous_Shopping_Street_at_Night_on_Foot_-_China_Walking_Tour.webm) | AmbienceX | CC BY 3.0 |
| [Bramwell](https://commons.wikimedia.org/wiki/File:Walking_in_Bramwell,_West_Virginia-CGdK9mVUfQw.webm) | James East | CC BY 3.0 |
| [Matoaka](https://commons.wikimedia.org/wiki/File:Walking_in_Matoaka,_West_Virginia-h1YOHswXNqo.webm) | James East | CC BY 3.0 |
| [Zürich, Spiegelgasse](https://commons.wikimedia.org/wiki/File:Spiegelgasse.ogv) | Albinfo | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| [Bielefeld, indoors](https://commons.wikimedia.org/wiki/File:Eyetracker_Walk_through_CITEC_Bielefeld.ogv) | Rüdiger Müller | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
