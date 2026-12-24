# Studio, 024-studio

Research and evidence live outside Git at ~/kelvin-build/studio. Six CLI fixtures in six.sh use private copies of the KiCad demos on kelvin-3. The box has Vulkan lavapipe and project-local models, but no stock 3dmodels directory. Use --height rather than -h: the top-level help handler intercepted -h with a zero exit and no picture.

Baseline: kelvin-cli built on the box, StickHub CLI pilot 1.987 s render including a 465 ms bake. PC --studio --side top --use-board-stackup-colors --bench 240 --width 2880 --height 1800 on StickHub: 15.60, 22.96, 15.84 ms. The original executable is in the PC seat scratch directory as kelvin-before.exe.

All six Sonnet research reports, the ranked research/playbook.md and milestone-1.md are in ~/kelvin-build/studio. Decision: integrate primary and area-light visibility on the GPU over multiple samples. The PC is not needed except for frame timing. The box has matching Debian KiCad 10.0.8 model data in ~/tmp/studio024/models/usr/share/kicad/3dmodels, passed through KICAD10_3DMODEL_DIR. No system install.

Inspected shots/before-angle.png and shots/angle-light.png. The automatic camera fills the frame with the overhanging capacitor on StickHub intact. Feather and Jetson now use their blue and black masks instead of green. The original box had no installed models and synthesized 70/48/195/65/0/1002 parts respectively. New results load only real model files unless --synth is requested. Air and Jetson have many missing custom assets. Stage two removes the visible shadow rectangle and the seam through the capacitor. The flat gold and pin edges on Feather still need work.

The orchestrator superseded the initial raster-only decision after shots/first.png. Use a real path tracer for stills and keep the 16-sample raster exposure for the live view. Inspected shots/light-exposure.png: less aliasing but the same flat reflections. No change to the PC assignment.

The offline CLI on kelvin-3 traced the Feather with two area lights, MIS, seven continuation bounces, instance and mesh BVHs, ground, aperture, a shared two-sided bake, and a normal and albedo guided filter. Pilot 480 × 300, four samples, 2011 ms. Inspected shots/pt-1.png at 1440 × 900, --studio dark --samples 48, 91444 ms first frame. RGB peaks 251/251/249. The switch reflects in the mask, the shell picks up blue, and the ground shadow follows the board. The top of the shell looks too white. The holes have residual noise.

Next: add actual pin and pad contacts, chip value marks and bevels. Check hardware query support in wgpu 30, compose lights from the assembly, finish app and agent integration, run blind comparisons, check tests and PC frame times. Never run cargo on the MacBook. Use ~/kelvin-build/box-sh kelvin-3 024-studio with the model directory above and VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json. Pause kelvin-3 when done.
