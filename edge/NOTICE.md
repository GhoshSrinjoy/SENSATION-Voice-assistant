# Sources of the data in this package

## Sentences for the commands

`tools/sentences.tsv` names the source of every sentence in its first column. The two files in `models` were trained on it.

| Source | Sentences | License | Authors |
|---|---:|---|---|
| massive | 2,794 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | [MASSIVE](https://github.com/alexa/massive), copyright Amazon.com Inc. or its affiliates. Its English part comes from [SLURP](https://github.com/pswietojanski/slurp) by Bastianelli, Vanzo, Swietojanski and Rieser |
| clinc | 1,699 | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) | [CLINC150](https://github.com/clinc/oos-eval) by Larson and others |
| vizwiz | 512 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | Questions of blind people from [VizWiz-VQA](https://vizwiz.org/tasks-and-datasets/vqa/) by Gurari and others |
| generated | 5,063 | none | Written by a language model, not by people, and checked afterwards |
| written | 2,278 | none | Written for this project |

What was changed: every sentence got a label for this program. The German sentences marked `-translated` are machine
translations that were checked and partly corrected. `tools/walking.txt` holds further patterns that were written for this project.

## Test picture

`crossing.bin` is a smaller copy of the photograph "[Some Folks Have No Sense](https://www.flickr.com/photos/78428166@N00/4825346691)"
by Tony Alter, [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/). The setup uses it to check whether a
graphics processor finds the same things as the main processor.

## What the setup loads

These files are not part of this package. `sensation-edge setup` loads them from their publishers.

* Detectors: [D-FINE](https://github.com/Peterande/D-FINE) by Peng and others, Apache License 2.0, converted by the ONNX Community.
* Questions about pictures: [VisionPsy2-850M](https://huggingface.co/qvac/VisionPsy2-850M-GGUF), Apache License 2.0, run by [llama.cpp](https://github.com/ggml-org/llama.cpp), MIT License.
* Maps: [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors, Open Database License, as files of regions from [Geofabrik](https://download.geofabrik.de).
