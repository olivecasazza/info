# charmbracelet/vhs tape
# Render with: vhs fanout-wasm-build.tape   (needs a consortium-tests checkout
#              at ~/Repositories/consortium-tests; the tape cds into it hidden)
# Produces:   fanout-wasm-build.gif (drop into ../fanout-wasm-build.gif)
#
# consortium driving a distributed Nix build on 8 unkernel wasm microVMs, one
# command per step. The fleet process only hosts the guests; everything after
# it is consortium (cast, claw, pinch, cascade-copy, molt) and plain Nix,
# against the consortium rev consortium-tests pins. The graph is a merge sort
# as 15 derivations, built twice: by Nix's own remote builders, then
# scatter-gather with consortium. Recorded live; every timing in it is real.
# `Wait` returns at the next prompt (`>`), i.e. when the command is done.

Output ../fanout-wasm-build.gif

Set Shell zsh
Set FontSize 12
Set Width 1000
Set Height 1000
Set Padding 20
Set TypingSpeed 20ms

Hide
Type "chmod -R u+w /tmp/fw 2>/dev/null; rm -rf /tmp/fw; cd ~/Repositories/consortium-tests && clear"
Enter
Show

# consortium at the rev this repo pins.
Type "export PATH=$(nix build --no-link --print-out-paths --inputs-from . consortium#consortium-cli)/bin:$PATH"
Enter
Wait@120s

# 8 guests, each with its own Nix store and sshd; writes ssh_config, a machines file, a cascade inventory.
Type "nix run .#fanout-wasm-build-fleet -- --count 8 --out-dir /tmp/fw &"
Enter
Wait+Screen@180s /fleet up/
Type "source /tmp/fw/env && clear"
Enter
Wait

Type "cast -c /tmp/fw/fleet.json health"
Enter
Wait@60s
Sleep 1500ms

Type `claw -w 'wasm[1-8]' -b -- 'nix --version; grep " /nix " /proc/mounts | cut -d" " -f1,3'`
Enter
Wait@60s
Sleep 2s
Type "clear"
Enter

# Hub: Nix's own scheduler, every guest a builder.
Type `time nix-build nix/fanout-wasm/build-demo -A root --arg leaves 8 --argstr salt hub --no-out-link --max-jobs 0 --builders @/tmp/fw/machines 2>&1 | grep "' on '"`
Enter
Wait@300s
Sleep 3s
Type "clear"
Enter

# Scatter-gather with consortium: relay the graph's source peer-to-peer ...
Type "src=$(nix-store --add nix/fanout-wasm/build-demo)"
Enter
Wait
Type "cascade-copy $src -i /tmp/fw/inventory.toml"
Enter
Wait@120s
Sleep 2s
Type "clear"
Enter

# ... then one claw per level: each guest evaluates the graph, pulls the child it lacks from its peer, builds.
Type "pinch -e 'wasm[1-8/2]'"
Enter
Wait
Sleep 1s
Type "claw -w 'wasm[1-8]' -- sh $src/step.sh 0 8 2>&1 | grep -v 'will be built\|^wasm[0-9]*:   '"
Enter
Wait@120s
Sleep 1500ms
Type "claw -w 'wasm[1-8/2]' -- sh $src/step.sh 1 8 2>&1 | grep -v 'will be built\|^wasm[0-9]*:   '"
Enter
Wait@120s
Sleep 1500ms
Type "claw -w 'wasm[1-8/4]' -- sh $src/step.sh 2 8 2>&1 | grep -v 'will be built\|^wasm[0-9]*:   '"
Enter
Wait@120s
Sleep 1500ms
Type "claw -w wasm1 -- sh $src/step.sh 3 8 2>&1 | grep -v 'will be built\|^wasm[0-9]*:   '"
Enter
Wait@120s
Sleep 2s
Type "clear"
Enter

# Gather only the root, and see who built what.
Type "out=$(nix eval --raw -f nix/fanout-wasm/build-demo --arg leaves 8 root.outPath)"
Enter
Wait
Type "nix copy --no-check-sigs --from ssh-ng://root@wasm1 $out && molt -b < $NIX_REMOTE$out/trace"
Enter
Wait@60s
Sleep 5s

Hide
Type "kill %1; sleep 2"
Enter
Sleep 3s
Type "chmod -R u+w /tmp/fw 2>/dev/null; rm -rf /tmp/fw"
Enter
Sleep 1s
