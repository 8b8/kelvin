# Studio, 024-studio

Research and evidence live outside Git at ~/kelvin-build/studio. Six CLI fixtures in six.sh use private copies of the KiCad demos on kelvin-3. The box has Vulkan lavapipe and project-local models, but no stock 3dmodels directory. Use --height rather than -h: the top-level help handler intercepted -h with a zero exit and no picture.

Baseline: kelvin-cli built on the box, StickHub CLI pilot 1.987 s render including a 465 ms bake. PC --studio --side top --use-board-stackup-colors --bench 240 --width 2880 --height 1800 on StickHub: 15.60, 22.96, 15.84 ms. The original executable is in the PC seat scratch directory as kelvin-before.exe.

All six Sonnet research reports, the ranked research/playbook.md and milestone-1.md are in ~/kelvin-build/studio. Decision: integrate primary and area-light visibility on the GPU over multiple samples. The PC is not needed except for frame timing. The box has matching Debian KiCad 10.0.8 model data in ~/tmp/studio024/models/usr/share/kicad/3dmodels, passed through KICAD10_3DMODEL_DIR. No system install.

Inspected shots/before-angle.png and shots/angle-light.png. The automatic camera fills the frame with the overhanging capacitor on StickHub intact. Feather and Jetson now use their blue and black masks instead of green. The original box had no installed models and synthesized 70/48/195/65/0/1002 parts respectively. New results load only real model files unless --synth is requested. Air and Jetson have many missing custom assets. Stage two removes the visible shadow rectangle and the seam through the capacitor. The flat gold and pin edges on Feather still need work.

Remaining: integrate the progressive exposure, align app and agent controls, compare held-out pictures blind and verify tests and frame times.
