# izanagi_kit

Zero-dependency building blocks for a game simulation that **replays
bit-identically** — and the tools to prove yours does.

Eleven modules do nothing but interrogate a simulation: audit it for
nondeterminism, search its state space for one that breaks an invariant,
*prove* no such state exists, minimise any counterexample to its shortest form,
monitor properties that span time, and check that saving and reloading changes
nothing. The rest of the crate is the deterministic substrate they rest on
(fixed-point maths, seeded RNG, world hashing) plus ordinary game systems
written so they stay hashable and replay-safe.

Every module is `std`-only, contains no `unsafe` (`#![forbid(unsafe_code)]`),
cannot panic in shipped code (`clippy::unwrap_used`/`expect_used`/`panic` are
`deny`), and is covered by tests. There are no runtime dependencies.

## Why

A game engine has a hard floor under a zero-dependency constraint: GPU, window,
and audio I/O all require FFI. Rather than fight that ceiling, this kit leans
into a terminal/headless target where the whole frame is text — which makes the
simulation **fully inspectable and deterministically replayable**. Bit-exact
replay is treated as a first-class feature, not an afterthought.

## Quickstart

Implement one trait, and every tool in the crate applies to your simulation.

```rust
use izanagi_kit::sim::{audit, Simulation};
use izanagi_kit::verify::{check_invariant, Verification};
use izanagi_kit::world_hash::{DetHash, Fnv1a};

// Your game state, however you model it.
#[derive(Clone)]
struct Purse {
    coins: i32,
}

// Two impls: how it advances, and how it hashes.
impl Simulation for Purse {
    type Input = i32;
    fn step(&mut self, delta: &i32) {
        self.coins = (self.coins + delta).clamp(0, 10);
    }
}
impl DetHash for Purse {
    fn det_hash(&self, h: &mut Fnv1a) {
        h.write_i32(self.coins);
    }
}

// Is it deterministic? `audit` double-runs it and rolls it back at every
// frame, then hands you a hash to pin as a regression value.
let report = audit(&Purse { coins: 5 }, &[-3, 2, -3], 2);
assert!(report.is_deterministic());

// Does a rule hold? Not "did random play find a violation" — whether one
// exists at all, across every state the simulation can reach.
let proof = check_invariant(
    Purse { coins: 5 },
    &[-3, 2],
    |p: &Purse, d: &i32| {
        let mut next = p.clone();
        next.step(d);
        next
    },
    |p: &Purse| p.coins >= 0,
    10_000,
);
assert!(matches!(proof, Verification::Holds { .. }));
```

See the whole pipeline applied to one simulation with a planted bug:

```text
cargo run --example verify_pipeline_demo
```

The rest of the crate is what a game needs around that core — entities and
sparse-set storage, fixed-point maths, seeded RNG with named sub-streams,
procedural generation, pathfinding, FOV, a text content pipeline — all written
so nothing they touch can break the replay guarantee.

## Modules

Everything here serves one promise: **a simulation that replays
bit-identically**. Not every module carries the same weight in keeping that
promise, so they fall into four tiers — read top-down:

## Start here

```text
cargo run --example verify_pipeline_demo
```

One dungeon room, one planted bug, and every verification tool in the crate
applied to it in turn — so you can see what the eleven checking modules add up
to without reading eleven sets of docs. Three unrelated techniques (bounded
model checking, property testing, delta debugging) converge on the same
two-input minimal cause, and only one of them can then go on to *prove* the
fixed version has no such state at all.


| Tier | What it is | Modules |
|---|---|---|
| **1. Determinism substrate** | Load-bearing. Break one of these and replay breaks. | `fixed`, `vec`, `rng`, `rng_xoshiro`, `noise`, `world_hash`, `replay`, `rollback`, `sim`, `dst`, `shrink`, `prop`, `plan`, `explore`, `temporal`, `recovery`, `verify`, `netinput`, `cmdqueue`, `bits`, `savefile`, `timestep` |
| `amplifyconf` | AWS Amplify Hosting `amplify.yml` |
| `appdaemon` | AppDaemon apps.yaml census |
| `bird` | BIRD routing daemon config census |
| `buildkitd` | BuildKit `buildkitd.toml` tables and settings counts |
| `colima` | Colima `colima.yaml` VM/kubernetes settings counts |
| `crio` | CRI-O `crio.conf` TOML tables and runtime/image/network settings counts |
| `esphome` | ESPHome device yaml census |
| `flyio` | Fly.io `fly.toml` |
| `frigate` | Frigate NVR config census |
| `frr` | FRRouting frr.conf census |
| `haproxy` | HAProxy haproxy.cfg census |
| `homeassistant` | Home Assistant configuration.yaml census |
| `k0sconf` | k0s `ClusterConfig` spec section and key counts |
| `k3sconf` | k3s `config.yaml` server/agent and component-arg key counts |
| `keepalived` | keepalived.conf census |
| `minikubeconf` | Minikube `config.json` driver/resources/kubernetes key counts |
| `nerdctl` | nerdctl `nerdctl.toml` daemon/CNI/registry key counts |
| `netlifyconf` | Netlify `netlify.toml` |
| `nodered` | Node-RED flows.json census |
| `openbgpd` | OpenBGPD bgpd.conf census |
| `openhab` | openHAB items/things/rules census |
| `platformsh` | Platform.sh `.platform.app.yaml`/`routes.yaml` |
| `railwayconf` | Railway `railway.json`/`railway.toml` |
| `renderconf` | Render `render.yaml` Blueprint |
| `squid` | squid.conf census |
| `vcl` | Varnish VCL census |
| `vercelconf` | Vercel `vercel.json` |
| `zigbee2mqtt` | zigbee2mqtt configuration.yaml census |
| `alloy` | Alloy model census |
| `dafny` | Dafny program census |
| `lf` | Lingua Franca .lf census |
| `mch` | B/Event-B .mch census |
| `promela` | Promela/SPIN model census |
| `tlaplus` | TLA+ spec census |
| `whyml` | Why3/WhyML program census |
| `adstxt` | ads.txt record census |
| `assetlinks` | Digital Asset Links JSON census |
| `btsnoop` | BTSnoop HCI log census |
| `csaf` | CSAF 2.0 document census |
| `csp` | Content-Security-Policy census |
| `cyclonedx` | CycloneDX SBOM census |
| `dlt` | AUTOSAR DLT log census |
| `erf` | pcap-ng/ERF record census |
| `hostmeta` | host-meta XRD census |
| `intoto` | in-toto link/layout census |
| `ipfix` | IPFIX message census |
| `netflow` | NetFlow v5/v9 census |
| `osv` | OSV advisory JSON census |
| `permissions` | Permissions-Policy census |
| `securitytxt` | security.txt census |
| `sflow` | sFlow datagram census |
| `slsa` | SLSA provenance census |
| `snoop` | RFC 1761 snoop capture census |
| `spdx` | SPDX SBOM census |
| `swid` | SWID tag census |
| `webfinger` | WebFinger JRD census |
| `amqp` | AMQP frame census |
| `analyze` | Analyze 7.5 image census |
| `dm3` | Gatan DM3 image census |
| `ecat` | ECAT7 image census |
| `gxf` | GXF grid census |
| `imap` | IMAP response census |
| `interfile` | Interfile header census |
| `irc` | IRC message census |
| `minc` | MINC image census |
| `nntp` | NNTP response census |
| `parrec` | Philips PAR/REC census |
| `pop3` | POP3 response census |
| `smtp` | SMTP transcript census |
| `xmpp` | XMPP stanza census |
| `grd` | GMT/netCDF grid census |
| `hus` | Husqvarna HUS embroidery census |
| `jef` | Janome JEF embroidery census |
| `msh` | Gmsh .msh census |
| `nas` | Nastran .nas/.bdf census |
| `neu` | Femap neutral census |
| `pec` | Brother PEC embroidery census |
| `pes` | Brother PES embroidery census |
| `studio3` | Silhouette Studio3 census |
| `su2` | SU2 mesh census |
| `unv` | I-DEAS UNV census |
| `vip` | Pfaff VIP embroidery census |
| `vp3` | Husqvarna VP3 embroidery census |
| `vtu` | VTK XML unstructured census |
| `gp` | Guitar Pro score (`parse`/`Gp` — `FICHIER GUITAR PRO v…` banner → version/major + u8-length title, GP7 `BCFZ` compressed form). |
| `requirements` | `requirements.txt` pip 依存定義(指定/ピン/範囲/include/オプション/extras/マーカー) |
| `pipfile` | Pipfile(TOML、source/依存/テーブル参照) |
| `setupcfg` | setup.cfg(metadata/options/entry_points セクション) |
| `toxini` | tox.ini(セクション/testenv:NAME/設定/継続項目) |
| `condarc` | .condarc(channels/リスト文脈/scalar 設定) |
| `condaenv` | environment.yml(channels/dependencies/pip/variables) |
| `pylintrc` | .pylintrc(セクション/disable・enable 件数/キー) |
| `postfix` | Postfix main.cf/master.cf(`key = value`+サービス行+継続行) |
| `dovecot` | Dovecot dovecot.conf(protocol/service/mailbox ブロック+`!include`) |
| `exim` | Exim4 configure(`begin <sec>`+driver/オプション+`${}` 展開) |
| `sendmail` | sendmail.cf(O/K/M/R/S/D/C/T/H/V コマンド行) |
| `spamassassin` | SpamAssassin cf(header/body/uri/meta ルール+score+whitelist) |
| `opendkim` | opendkim.conf(`Key value` DKIM milter 設定) |
| `opendmarc` | opendmarc.conf(`Key value` DMARC milter 設定) |
| `wireguard` | WireGuard `wg.conf`/`wg-quick.conf` — `[Interface]`/`[Peer]` セクション、`PrivateKey`/`Address`/`AllowedIPs`/`Endpoint` 等 |
| `openvpn` | OpenVPN `.ovpn` — `remote`/`ca`/`tls-auth`/`cipher` 等のディレクティブと `<ca>`/`<key>` インラインブロック |
| `swanctl` | strongSwan `swanctl.conf` — `connections`/`pools`/`secrets`/`authorities` グループ、IKE/ESP プロポーザル |
| `xl2tpd` | xl2tpd `xl2tpd.conf` — `[global]`/`[lns]`/`[lac]` セクション、`ip range`/`pppoptfile` 等オプション |
| `pptpd` | Poptop `pptpd.conf`/`options.pptpd` — `localip`/`remoteip`/`require-mppe-128`/`ms-dns` 等 |
| `zerotier` | ZeroTier `local.conf` JSON — `settings`(port/update/relay/multipath)/`virtual`/`physical` |
| `tailscale` | Tailscale `acl.hujson` — `acls`/`tagOwners`/`groups`/`hosts`/`tests`/`ssh`/`grants` セクション |
| `kustomize` | Kustomize `kustomization.yaml` census: `kind: Kustomization` + resources/bases/components/crds + images/patches/replacements + `*Generator` entries |
| `helmfile` | Helmfile `helmfile.yaml` census: `releases:`/`repositories:`/`environments:`/`helmfiles:`/`helmDefaults:` sections + release entries |
| `skaffold` | Skaffold `skaffold.yaml` census: `apiVersion: skaffold/v*` + build/test/deploy/profiles sections + `- image:` artifacts |
| `kindconf` | kind cluster config census: `kind: Cluster` + `nodes:` `- role:` entries + networking + kubeadm/containerd patches + featureGates |
| `k3d` | k3d cluster config census: `apiVersion: k3d.io/v1alpha*` + servers/agents/ports/volumes/env/registries/options |
| `tiltfile` | Tiltfile (Starlark) census: `k8s_yaml`/`docker_build`/`k8s_resource`/`local_resource`/`helm`/`load`/`config.*` call sites + resource deps |
| `containerd` | containerd `config.toml` census: `[plugins."io.containerd.*"]` subtrees + grpc/cni/metrics/debug/timeouts sections |
| `vimrc` | `.vimrc`/`init.vim` census: `set`/`let`/`*noremap`/`autocmd`/`function`/`command`/`Plug` ステートメント |
| `vscodeconf` | VS Code `settings.json` (JSONC) census: `editor.*`/`workbench.*`/`files.*`/`terminal.*` 名前空間 + `[lang]` 上書きセクション |
| `helix` | Helix `config.toml`/`languages.toml` census: `[editor.*]`/`[keys.*]` テーブル + `[[language]]`/`[[language-server]]` エントリ |
| `zedconf` | Zed `settings.json` census: `theme`/`buffer_font*`/`vim_mode`/`base_keymap`/`lsp`/`project_panel` 等 ~110 キー |
| `emacs` | `init.el`/`.emacs`/`.spacemacs` census: `(setq*`/`(use-package`/`(require`/`(add-hook`/key バインド/`(defun`/`(custom-set-*` |
| `ideavim` | `.ideavimrc` census: vim 系 `set`/`*map` + IdeaVim 拡張 `<Action>(…)`/`sethandler`/`let g:ideavim*` |
| `nanorc` | GNU nano `.nanorc` census: `set`/`unset`/`bind`/`include`/`syntax`/`color`/`linter`/`formatter` |
| `starship` | Starship `starship.toml` census: `format`/`add_newline` トップキー + `[module]`/`[palettes.*]`/`[custom.*]`/`[env_var.*]` テーブル |
| `fishconf` | fish `config.fish` census: `set`/`abbr`/`alias`/`function`/`source`/`bind` + `if`/`for`/`switch`/`end` 等 |
| `nuconf` | Nushell `config.nu`/`env.nu` census: `$env.*`/`$env.config` + `def`/`alias`/`let`/`use`/`source`/`overlay` |
| `inputrc` | Readline `.inputrc` census: `set var val` + `$if`/`$else`/`$endif`/`$include` + `"seq": func` キーバインド |
| `envrc` | direnv `.envrc` census: `export` + `use`/`layout`/`dotenv`/`source_*`/`watch*`/`PATH_add` 等ヘルパー |
| `zshrc` | `.zshrc` census: `export`/`setopt`/`alias`/`zstyle`/`bindkey`/`autoload`/`function`/`add-zsh-hook`/`eval` |
| `bashrc` | `.bashrc` census: `export`/`alias`/`shopt`/`source`/`bind`/`function` + `PS1`/`HIST*`/`PROMPT_COMMAND` 代入 |
| `clangformat` | `.clang-format` census: `BasedOnStyle`/`IndentWidth`/`ColumnLimit`/`UseTab` 等 + `IncludeCategories` `- ` 項目 |
| `clangtidy` | `.clang-tidy` census: `Checks:`/`WarningsAsErrors:` の `+`/`-` glob + `CheckOptions:` `- key:`/`value:` |
| `cpplint` | `CPPLINT.cfg` census: `linelength`/`root`/`headers`/`exclude_files` + `filter=` の `+`/`-` トークン |
| `detekt` | `detekt.yml` census: `build`/`style`/`complexity` 等セクション + ルールブロック/`active:`/`excludes:` |
| `ktlint` | ktlint `.editorconfig` census: `[*.{kt,kts}]` + `ktlint_*`/`ij_kotlin_*`/`ij_kt_*` プロパティ分類 |
| `rubocop` | `.rubocop.yml` census: `AllCops`/`Dept/Cop:` ブロック + `require`/`inherit_*`/`Exclude:` スコープ追跡 |
| `swiftlint` | `.swiftlint.yml` census: `disabled/opt_in/only/analyzer_rules` + `custom_rules:` + ルール別設定 |
| `tsconfig` | `tsconfig.json`/JSONC census: `compilerOptions`/`extends`/`include`/`references`/`watchOptions` 全 `"key":` + bool/配列/コメント |
| `denoconf` | `deno.json(c)` census: `tasks`/`imports`/`lint`/`fmt`/`compilerOptions`/`workspace`/`unstable` 等全 `"key":` + bool/配列 |
| `bunfig` | `bunfig.toml` census: `[install]`/`[run]`/`[test]`/`[serve]`/`[smol]`/`[telemetry]` 等セクション + `key = value` |
| `angularconf` | `angular.json` census: `projects` 内プロジェクト名 + `architect`/`targets` ブロック + `builder`/`executor` |
| `turboconf` | `turbo.json` census: `pipeline`/`tasks` 内タスク名キー + `dependsOn`/`outputs`/`env`/`globalEnv` |
| `nxconf` | `nx.json` census: `targetDefaults` ターゲット + `namedInputs` + `generators`/`tasksRunnerOptions`/`workspaceLayout` |
| `lerna` | `lerna.json` census: `version`/`packages`/`npmClient` + `command.*` サブコマンド設定キー |
| `sonarr` | Sonarr `config.xml` (`<InstanceName>Sonarr`, `<Port>8989`, `<ApiKey>`, `<AuthenticationMethod>`) の設定・真偽値・コメント計数。 |
| `radarr` | Radarr `config.xml` (`<InstanceName>Radarr`, `<Port>7878`, `<RecycleBin>`, `<Theme>`) の設定・真偽値計数。 |
| `lidarr` | Lidarr `config.xml` (`<InstanceName>Lidarr`, `<Port>8686`, `<Branch>`) の設定・真偽値計数。 |
| `prowlarr` | Prowlarr `config.xml` (`<InstanceName>Prowlarr`, `<Port>9696`, `<HistoryCleanupDays>`) の設定・真偽値計数。 |
| `jellyfin` | Jellyfin `system.xml`/`options.xml`(`<ServerConfiguration>` + `<VirtualFolder>`/`<ImageOptions>`/`<LibraryOptions>`/`<CachePath>`)の入れ子・設定・真偽値計数。 |
| `plexconf` | Plex `Preferences.xml`(`<Preferences MachineIdentifier=`/`ProcessedMachineIdentifier=`/`AcceptedEULA=`/`FSEventLibraryUpdatesEnabled=` 属性列挙)の属性・真偽値計数。 |
| `kodiadv` | Kodi `advancedsettings.xml`(`<advancedsettings>` + `<video>`/`<network>`/`<videolibrary>`/`<samba>`/`<buffermode>`)のセクション・設定計数。 |
| `mpd` | mpd.conf(`key "value"` + `audio_output {`/`playlist_plugin {`/`decoder {`/`resampler {` ブロック)の設定・ブロック計数。 |
| `mopidy` | mopidy.conf(`[core]`/`[audio]`/`[http]`/`[mpd]`/`[local]`/`[spotify]` 等セクション + `key = value` + `enabled =`)のINI計数。 |
| `beets` | beets config.yaml(`directory:`/`library:`/`plugins:`/`import:`/`match:`/`paths:` + プラグインセクション)のトップキー・リスト・ネスト計数。 |
| `picard` | MusicBrainz Picard `Picard.ini`(`[application]`/`[setting]`/`[plugins]` + `server_host`/`save_images_*`/`enabled_plugins`)の設定計数。 |
| `ncmpcpp` | ncmpcpp config(`mpd_*`/`ncmpcpp_directory`/`visualizer_*`/`*_color` キー)+ bindings ファイル(`def_key`)の設定・バインド計数。 |
| `cmus` | cmus autosave/rc(`set key=val`/`bind common`/`colorscheme`/`view`/`add`/`fset`/`factivate` コマンドファイル)のコマンド計数。 |
| `snapcast` | snapserver.conf(`[server]`/`[stream]`/`[http]`/`[tcp]` + `stream = pipe:///`/`codec`/`sampleformat`/`chunk_ms`)のINI計数。 |
| `sops` | `.sops.yaml`(`creation_rules:` `- path_regex:` + `kms:`/`age:`/`pgp:`/`azure_kv:`/`gcp_kms:`/`hc_vault:` キー発生源)のルール・キー計数。 |
| `gitleaks` | `gitleaks.toml`(`[[rules]]` + `id`/`regex`/`secretGroup`/`keywords`/`entropy` + `[extend]`/`[whitelist]`)のルール・検出子計数。 |
| `secretsbaseline` | detect-secrets `.secrets.baseline`(`plugins_used`/`filters_used`/`results` + `hashed_secret`/`is_verified`)の検出・検証済み計数。 |
| `talisman` | `.talismanrc`(`fileignoreconfig:` `- filename:`/`checksum:`/`allowed_patterns`/`threshold`/`scope:`)の無視・パターン計数。 |
| `gitsecret` | `.gitsecret`(gitignore 風の秘匿対象パス一覧、`!` 否定行)のパターン計数。 |
| `vaultagent` | Vault Agent `.hcl`(`auto_auth`/`method`/`sink`/`template`/`listener`/`exit_after_auth`)のブロック・代入計数。 |
| `keepassxc` | KeePassXC `keepassxc.ini`(`[General]`/`[GUI]`/`[Browser]` + `SingleInstance`/`AutoType*`/`BrowserIntegration_*`)の設定計数。 |
| `bootini` | Windows boot.ini census |
| `cmdbat` | Windows .bat/.cmd batch census |
| `dossys` | DOS CONFIG.SYS/AUTOEXEC census |
| `inffile` | Windows driver .inf census |
| `regfile` | Windows .reg registry census |
| `unattend` | unattend.xml answer-file census |
| `winini` | Windows 3.x win.ini census |
| `fossilconf` | Fossil SCM settings census |
| `gitattributes` | .gitattributes census |
| `gitignore` | .gitignore patterns census |
| `gitmodules` | .gitmodules census |
| `hgignore` | .hgignore patterns census |
| `hgrc` | Mercurial hgrc census |
| `svnconf` | Subversion config/servers census |
| `docsify` | Docsify $docsify config census |
| `docusaurus` | docusaurus.config.js census |
| `hexo` | Hexo _config.yml census |
| `hugoconf` | Hugo site config census |
| `jekyll` | Jekyll _config.yml census |
| `mkdocs` | mkdocs.yml census |
| `zola` | Zola config.toml census |
| `icecast` | Icecast `icecast.xml` |
| `mediamtx` | MediaMTX `mediamtx.yml` |
| `motionconf` | Motion `motion.conf` |
| `mplayerconf` | MPlayer `config` |
| `mpv` | mpv `mpv.conf` |
| `obsconf` | OBS Studio `global.ini`/`basic.ini` |
| `vlcrc` | VLC `vlcrc` |
| `lsf` | IBM LSF `lsb.*` |
| `monit` | Monit `monitrc` |
| `pm2` | PM2 `ecosystem.config.js` |
| `quartz` | Quartz `quartz.properties` |
| `sidekiq` | Sidekiq `sidekiq.yml` |
| `slurm` | Slurm `slurm.conf` |
| `supervisor` | Supervisor `supervisord.conf` |
| `apparmor` | AppArmor プロファイル |
| `containersconf` | Podman `containers.conf` |
| `dockerdaemon` | Docker `daemon.json` |
| `policyjson` | sigstore `policy.json` |
| `registriesconf` | containers `registries.conf` |
| `seccomp` | seccomp-bpf プロファイル JSON |
| `storageconf` | containers `storage.conf` |
| `dinit` | Dinit サービスファイル |
| `inittab` | sysvinit `/etc/inittab` |
| `openrc` | OpenRC runscript |
| `procd` | OpenWrt procd init |
| `runit` | runit `run` スクリプト |
| `s6rc` | s6-rc execline スクリプト |
| `upstart` | Upstart `.conf` ジョブ |
| `feast` | Feast feature_store.yaml (project/provider/stores) |
| `greatexp` | great_expectations.yml (stores/data_docs_sites/datasources) |
| `hydraml` | Hydra conf/config.yaml (defaults/_target_/補間) |
| `ipythonconf` | ipython_config.py (traitlets c.* 代入/namespace) |
| `jupyterconf` | jupyter_notebook_config.py (traitlets c.* 代入) |
| `kedro` | Kedro catalog/settings/parameters.yml (dataset 型定義) |
| `metaflow` | Metaflow config.json (METAFLOW_* キー) |
| `btrbk` | btrbk.conf (volume/subvolume/target 階層) |
| `duplicacy` | Duplicacy .duplicacy/preferences (storage エントリ) |
| `rcloneconf` | rclone.conf ([remote] スタンザ/backend 型) |
| `resticprofile` | resticprofile profiles.yaml (profile/schedule) |
| `rsnapshot` | rsnapshot.conf (retain/backup/cmd_* タブ区切り) |
| `syncthingconf` | Syncthing config.xml (folder/device/gui/options) |
| `unison` | Unison .prf (root/path/ignore 行) |
| `certbot` | certbot cli.ini/renewal conf (hook/authenticator/installer) |
| `cfssl` | CFSSL config.json (signing profiles/usages/auth_keys) |
| `dehydrated` | dehydrated config (`CA`/`CHALLENGETYPE`/`WELLKNOWN`) |
| `easyrsa` | EasyRSA vars (`set_var EASYRSA_*`/`export KEY_*`) |
| `lego` | lego env/ini (`LEGO_*` + provider credential サフィックス) |
| `minica` | minica.conf (CA/DN/extensions/crl/ocsp セクション) |
| `stepca` | step-ca ca.json (provisioners/claims/dnsNames) |
| `airflow` | Airflow DAG census |
| `algolia` | Algolia settings JSON census |
| `argocd` | Argo CD Application census |
| `argowf` | Argo Workflows manifest census |
| `consul` | Consul agent/service conf census |
| `dagster` | Dagster workspace.yaml census |
| `dbt` | dbt project/profiles census |
| `envoy` | Envoy bootstrap YAML census |
| `esmapping` | Elasticsearch mapping census |
| `essettings` | Elasticsearch settings census |
| `istio` | Istio CR census |
| `kong` | Kong config/declarative census |
| `kubeflow` | Kubeflow Pipeline spec census |
| `linkerd` | Linkerd config census |
| `meili` | Meilisearch settings census |
| `nginx` | nginx.conf census |
| `prefect` | Prefect flow/deployment census |
| `solrconfig` | Solr solrconfig.xml census |
| `solrschema` | Solr schema.xml census |
| `traefik` | Traefik config census |
| `typesense` | Typesense collection census |
| **2. Deterministic algorithms** | Where nondeterminism usually sneaks into a game (unordered iteration, float, address dependence) — the vetted versions. | `pathfinding`, `fov`, `geometry`, `gridcast`, `graph`, `pack`, `zorder`, `msquares`, `flow`, `hungarian`, `lsystem`, `poly`, `rdp`, `fenwick`, `ahocor`, `diff`, `trie`, `segtree`, `bipartite`, `tsp`, `rle`, `segment`, `euler`, `rmq`, `closestpair`, `interval`, `mapgen`, `wfc`, `tilemap`, `spatial_hash`, `influence`, `voronoi`, `delaunay`, `hexgrid`, `maze`, `passability`, `autotile`, `turn`, `entity`, `sparse_set`, `observe`, `arch`, `relations`, `multimap` |
| **3. Content pipeline** | Author game data as text, then prove it well-formed before it reaches the sim. | `content`, `parser`, `serializer`, `validator`, `loader`, `diag_json`, `diag_render` |
| **4. Gameplay conveniences** | Ordinary systems (inventory, shops, quests, UI…) written to be hashable and replay-safe. Nothing in tier 1 depends on them — worked examples you may freely replace. | everything else |

If you adopt one thing, adopt tier 1: implement `sim::Simulation` for your
state and call `sim::audit` on it — one call runs a double-run check and a
rollback-resimulation check and reports the final hash to pin.

The capability map — with per-feature implementation status — lives in
[`GAME_DEV_TAXONOMY.md`](./GAME_DEV_TAXONOMY.md); contracts are in
[`SPEC.md`](./SPEC.md). The core foundations:

| Module | Responsibility |
|--------|----------------|
| `entity` | Generational entity handles; stale handles are rejected. |
| `sparse_set` / `arch` | O(1) component storage and an archetype table; cheap composition changes. |
| `observe` | `Observed<T>` wraps `SparseSet` and emits `ComponentEvent`s (added / replaced / removed) into a drainable queue — the push half of change detection, complementing `change`'s pull. |
| `fixed` | Q16.16 fixed-point with **saturating** arithmetic for cross-platform determinism. |
| `rng` | SplitMix64 seeded PRNG; replay-safe randomness. |
| `timestep` | Fixed-timestep accumulator with a death-spiral guard. |
| `world_hash` | FNV-1a per-frame state checksum for bit-exact replay assertions. |
| `replay` | Trace recording, desync localisation, and snapshot resimulation (rollback). |
| `trace_edit` | `truncate` / `fork` / `diff` for persistent `IZTR` replay traces — cut, branch (prefix replay-verified), and locate the first diverging tick. |
| `trace_forensics` | Desync forensics — compares two recorded traces (seed, inputs, hashes) and attributes the first divergence to its cause (input divergence, simulation divergence, length mismatch, different runs) as a structured report. |
| `proof` | Proof-carrying execution (IZPF): a SHA-256-bound witness of a run (seed, initial state, inputs, every per-tick hash), verified by re-execution or against a recorded IZTR trace. |
| `sim` | The one `Simulation` trait every verification tool consumes, plus `audit()` — a single call that double-runs the sim, rollback-resimulates it, and reports the final hash. |
| `sim_emulator` | The unit-test handle on a simulation: own the state, step it one tick at a time, inspect it between ticks, and check each tick's hash as it is produced — `verify` stops on the diverging tick with the diverged state still in hand, where `check_trace` runs to the end first. |
| `rollback` | Bounded snapshot ring (`SnapshotRing`) and a GGRS-style `sync_test` that rolls back every frame to catch step-function nondeterminism. |
| `dst` | Deterministic Simulation Testing: seed sweeps with per-tick invariants and one-line `(seed, tick)` failure reproduction. |
| `plan` | Planning-based test synthesis — BFS over the state space for a shortest input sequence satisfying a goal ("can the player reach X" becomes an executable replay). |
| `explore` | Archive-based exploration (Go-Explore) — remember every state reached, return to it deterministically, explore onward. Scales past where BFS stalls; hands back a replayable path per state. |
| `temporal` | Temporal property monitors (runtime verification) — `always` / `eventually` / `until` / `precedes` / `responds_within` over a tick stream, with LTL₃ anytime verdicts and a definite finite-trace verdict. Drops straight into a `dst_sweep` invariant. |
| `recovery` | Crash-recovery testing — inject a save/restore cycle after every input and prove the run continues identically. Catches save formats that silently drop a field, including fields the state hash does not cover. |
| `verify` | Bounded model checking — enumerate every reachable state and either prove an invariant holds throughout, or return the shortest input sequence that breaks it. A proof is reported distinctly from "ran out of budget". `check_temporal` crosses the state space with a `temporal` monitor to verify ordering properties no single-state predicate can express. |
| `shrink` | Delta debugging (`ddmin`) — reduce a failing input sequence to a 1-minimal one. |
| `prop` | Property-based testing (QuickCheck) — random sequences, checked property, counterexample returned already shrunk. Plus model-based / differential testing (`forall_model`) — run the real sim in lockstep with a trusted reference model and shrink any diverging command sequence. |
| `netinput` | Transport-agnostic multi-player input prediction and misprediction detection for rollback netcode (`NetInputBuffer`), plus `AdaptiveDelay` tuning input delay to the measured misprediction rate. |
| `content` / `parser` / `serializer` / `validator` / `loader` / `bundle_verify` | The text→ECS content pipeline (see below), plus the bundle determinism audit. |
| `mapgen` / `wfc` / `multimap` / `maze` | Procedural dungeons (room-placement, cellular-automata caves, BSP partitions, drunkard's-walk caverns, Bridson Poisson-disc scatter, `carve_corridors` TinyKeep-style weighted tunneling, Wilson's uniform-spanning-tree perfect mazes), Wave Function Collapse, multi-level worlds. |
| `fov` / `pathfinding` / `influence` / `fsm` / `hfsm` | Symmetric FOV (binary + distance-attenuated), (weighted) A* + `min_cost_path` over arbitrary enter-costs + path smoothing + Dijkstra flow maps + rescanned flee/safety maps + frontier-seeking auto-explore, influence maps, flat and hierarchical (parent-state + wildcard) state machines. |
| `ability` / `behavior` | Unified skill system (mana/cooldown/range/effect resolution in one call) and hierarchical behavior trees (sequence/selector/invert/repeat leaves) for game AI. |
| `aabb` / `spatial_hash` / `passability` | Axis-aligned bounding-box overlap, spatial-hash broad-phase queries, and a grid passability/collision layer. |
| `geometry` | Bresenham lines / line-of-sight and integer distance metrics (Manhattan, Chebyshev, Euclidean). |
| `gridcast` | Amanatides–Woo grid ray traversal (`grid_ray`, `ray_blocked_at`, `clear_los`) — every cell a segment enters, exact corner-exit semantics, symmetric in either direction. |
| `graph` | Deterministic algorithms on `u32` adjacency lists — Tarjan SCC (`strongly_connected`), `articulation_points`, `bridges`, Kahn lexicographic `topo_sort`, and `UnionFind`. |
| `pack` | Skyline (bottom-left) rectangle bin packing (Jylänki 2010) — deterministic `pack_skyline` for atlases, inventories, dialog tiling. |
| `zorder` | Morton (z-order) and Hilbert space-filling-curve codes (`morton_encode`/`decode`, 2D+3D and 64-bit variants, `hilbert_encode`/`decode`, `spatial_sort`, `morton_key`) — locality-preserving deterministic ordering for spatial keys. |
| `msquares` | Marching-squares iso-contour extraction on integer fields (`case_index`, `contour_segments`, `contour_loops`) — canonical saddle resolution, doubled-coordinate segments, loop chaining. |
| `flow` | Edmonds–Karp max-flow / min-cut (`FlowNet`, `max_flow`, `min_cut`, `flow_on`) — bottleneck and partition analysis on capacity networks. |
| `hungarian` | `assign_min_cost`: Kuhn–Munkres minimum-cost assignment on `n ≤ m` matrices — unit→target matching and build-order style problems. |
| `lsystem` | Deterministic L-system rewriting + integer turtle (`expand`, `turtle_cells`, `DIRS_4`/`DIRS_8`/`DIRS_HEX`) — branching plants and procedural structures drawn through `gridcast`. |
| `poly` | Exact `i128` 2D polygon ops (`area2` shoelace, `point_in_polygon` even-odd + boundary, `convex_hull` Andrew monotone chain, `ear_clip` triangulation). |
| `rdp` | Ramer–Douglas–Peucker polyline simplification (`simplify`, `simplify_loop`) — integer-exact, the canonical downstream pass for `msquares` contours. |
| `fenwick` | Fenwick tree / BIT over `i64` (`add`, `prefix_sum`, `range_sum`, `lower_bound` order statistic) — `O(log n)` running totals for leaderboards and weighted picks. |
| `ahocor` | Aho–Corasick multi-pattern `&[u8]` matcher (`scan` → `(end_pos, pattern)` in scan order, `O(text + hits)`, overlaps included). |
| `diff` | Myers `O(ND)` minimal edit scripts (`diff`, `hunks`, `apply`) + `levenshtein` / `lcs_len` — field-level diffs for desync reports and diagnostics. |
| `trie` | Byte trie (`insert`/`remove`/`contains`/`starts_with`/`keys_with_prefix`) — `BTreeMap` children give byte-lexicographic listings; the did-you-mean candidate source for `diff::levenshtein`. |
| `segtree` | `SegTree` range min / max / sum over `i64` with point `set` (`range_stats` returns all three in one `O(log n)` walk) — sliding-window aggregates where `fenwick` only does prefix sums. |
| `bipartite` | `hopcroft_karp` `O(E·√V)` maximum bipartite matching + `kuhn_match` parity oracle — unweighted unit↔job pairing, complementing `hungarian`'s weighted assignment. |
| `tsp` | Deterministic tour heuristics (`nn_tour` nearest-neighbour, `tsp_2opt` first-improvement descent, `tour_cost`) — canonicalized rotation + orientation; patrol routes and visit-all missions. |
| `rle` | Run-length coding (`encode`/`decode`, `encode_u32`/`decode_u32`) — the cheapest lossless compaction before `bits` wire packing; malformed input decodes to `None`. |
| `segment` | Integer-exact segment predicates (`segments_intersect`, `point_on_segment`, `point_segment_dist2`, `segment_dist2`) — `i128` orientation tests; `dist2` is a ceiling, so `== 0` iff the point is exactly on the segment. |
| `euler` | `euler_walk` — Hierholzer Eulerian circuit/path over an undirected multigraph (self-loops and parallel edges included); `None` on odd-degree or disconnected input. |
| `rmq` | `SparseTable` — static `O(1)` range min/max after `O(n log n)` build; the query-hot complement to `segtree`'s updatable tree. |
| `closestpair` | `closest_pair` — `O(n log n)` divide-and-conquer closest pair of points in `i128` squared distance; lexicographic `(dist², p, q)` tie-break makes the answer content-defined. |
| `interval` | `IntervalSet` — sorted disjoint half-open `i64` intervals (`insert`/`remove`/`clip`/`contains`/`overlaps`); occupancy and reservation bookkeeping. |
| `cron` | `Cron::parse` + `next_after`/`next_n_after` — 5-field cron next-fire times on the millisecond timeline; POSIX OR-rule for dom/dow, `7 ≡ 0` Sunday, Quartz `a/n` steps. Event cooldowns and spawn schedules. |
| `fuzzy` | fzf-style subsequence scoring (`score`, `rank`, `rank_str`) — consecutive-run-dominant weights, boundary bonuses, deterministic total order (score → length → bytes → index). Command palettes and did-you-mean pickers. |
| `stats` | `RunningStats` — Welford online moments in `i64·SCALE` fixed point (`push`/`merge`/`mean`/`variance`/`sample_variance`/`stddev`); Chan parallel-merge keeps shards joinable. Telemetry and balance dashboards without storing samples. |
| `markov` | `NameGen` — order-k byte-level Markov name generator driven by `SplitMix64`; cumulative-weight tables in `BTreeMap` make the chain a pure function of `(corpus, seed)`. NPC/place/item naming. |
| `lttb` | `lttb` — Largest-Triangle-Three-Buckets downsampling (Steinarsson 2013) in `i128` twice-area math; endpoints preserved, order-preserving subsequence. Dense time-series → small HUD charts. |
| `ntheory` | `gcd`/`lcm`/`extgcd`/`mod_inv`/`mod_pow`/`crt2`/`crt` — the modular-arithmetic backbone: Bézout inverses and Chinese Remainder composition for periodic-event alignment and residue addressing. |
| `lca` | `Lca` — binary-lifting lowest common ancestor over a rooted forest (`new`/`depth`/`ancestor`/`lca`/`dist`); cycles and out-of-range parents mark nodes invalid. Zone trees, skill trees, entity hierarchies. |
| `huffman` | `encode`/`decode`/`build_book` — canonical Huffman codec: the wire is a `(symbol, length)` table plus MSB-first packed bits, a pure function of the corpus. The entropy layer between `rle` and `bits`. |
| `treap` | `Treap` — deterministic ordered `u64` set: BST + min-heap over `splitmix64(key^seed)` priorities via merge/split. Shape depends only on the key set, never on insertion order; `rank`/`select` order statistics included. |
| `kmp` | `Kmp` — Knuth–Morris–Pratt single-pattern search (`find`/`find_all`/`count`) plus a `Stream` variant that accepts bytes one at a time for chunk-fed protocols. `ahocor` covers the multi-pattern case. |
| `vclock` | `VClock` — Lamport/Fidge–Mattern vector clocks: `tick`/`merge`/`compare` give the four-way causal order (`Before`/`After`/`Equal`/`Concurrent`), so diverged peer histories are provably distinguishable — the desync-report predicate. |
| `merkle` | `Merkle` — binary hash tree over domain-tagged `u64` leaf hashes: `root`/`proof`/`verify`/`first_diff`. Peers compare roots to learn *whether* state diverged, then descend to the first bad leaf in `O(log n)` node comparisons. |
| `bloom` | `Bloom` — seeded Bloom filter: Kirsch–Mitzenmacher double hashing from a `Fnv1a` pair. One-sided error — inserted keys are always reported present; `sizing` gives the (bits, probes) heuristic for a target item count. |
| `delta` | `diff_sorted`/`apply_sorted`/`Delta` — snapshot deltas over ordered `u64→u64` maps with a canonical wire form (ascending-key delta varints over `bits`). `Del` of an absent key fails closed. |
| `lzss` | `compress`/`decompress` — greedy LZ77-family codec on the `bits` wire (4096 window, match 3–18, length header). Completes the `rle`→`lzss`→`huffman` ladder; malformed streams decode to `None`. |
| `rolling` | `Rolling`/`hash_bytes`/`find_all`/`chunks` — Rabin–Karp mod-2^64 polynomial fingerprints: fixed-window rolling hash, multi-match search, and content-defined chunk boundaries (`hash & mask == 0` inside `[min, max]`), so a local edit only perturbs nearby chunks — the delta-sync fingerprint layer. |
| `suffix` | `SuffixArray` — prefix-doubling suffix array + Kasai LCP: `sa`/`lcp`/`search` (all occurrences in `O(pat log n + hits)`), `longest_repeated`, `distinct_substrings`. Corpus introspection: what did `markov` memorize. |
| `kdtree` | `KdTree` — static median-split 2-D spatial index over `(i32, i32)`: `nearest`/`within`/`in_rect` in expected `O(log n)`, pure function of the point set, squared `i128` distances, lexicographic tie-breaks. |
| `twosat` | `TwoSat` — 2-SAT via the implication graph on `graph::strongly_connected`: `add_clause`/`add_unit`/`add_implies`/`add_equiv`/`add_xor`, `solve` returns a canonical satisfying assignment or `None`. Key-and-lock and pairwise-exclusion constraints. |
| `minimax` | `Game`/`score`/`best_move` — deterministic negamax with alpha-beta: canonical move order, first-move tie-breaks, ply-discounted terminal scores. Exhaustive tactics/board AI with zero randomness. |
| `perm` | `identity`/`is_valid`/`compose`/`inverse`/`cycles`/`sign`/`order`/`apply`/`rank`/`unrank` — permutation algebra plus Lehmer-code factoradic ranking (n ≤ 20): canonical cycle form, parity, group order, and a bijection between perms and `0..n!` for content seeding. |
| `conv` | `convolve`/`convolve_i64` — number-theoretic-transform convolution mod `998244353` (primitive root 3, `u128` intermediates): `O(n log n)` polynomial products for dice-sum distributions and generating-function counts. `convolve_i64` returns `None` rather than a wrapped answer when the exact bound would overflow the modulus. |
| `manacher` | `odd_radii`/`even_radii`/`longest_palindrome`/`count_palindromes` — Manacher's `O(n)` palindrome structure (d1/d2 arrays). String symmetry queries for name linting and seed prettiness. |
| `gauss` | `det`/`solve`/`rank` — Bareiss fraction-free Gaussian elimination over `i64` matrices with `i128` intermediates: exact determinants, exact rational solutions `(num, den)`, and exact rank. `None` = provably singular. |
| `bezier` | `cubic_pos`/`catmull_pos`/`flatten_cubic`/`flatten_catmull` — integer-exact parametric curves evaluated at rational `t = num/den`: every coordinate a reduced `i128` fraction — bit-identical camera paths and patrol routes. |
| `kmv` | `Kmv` — K-minimum-values distinct-count sketch: the `k` smallest seeded hashes; exact below `k`, `(k−1)·2⁶⁴/vₖ` estimate above; merge = union of minima. |
| `cms` | `CountMin` — count-min sketch frequency estimation: `depth×width` counter matrix, one-sided error (`estimate ≥ truth` always), elementwise merge. |
| `quantile` | `Quantile` — Greenwald–Khanna ε-approximate quantiles: `(v,g,δ)` tuples with periodic compaction; `|true_rank − φ·n| ≤ ε·n` on every answer. |
| `chash` | `pick`/`pick_top`/`distribution` — rendezvous (HRW) consistent hashing: argmax seeded weight per key; removing a node remaps only its keys. |
| `lzw` | `encode`/`decode` — LZW phrase-table codec, 12-bit codes on `bits` (dict cap 4096, KwKwK decoder case handled); the wire carries no dictionary — rebuilt in lockstep. |
| `minhash` | `signature`/`estimate`/`union`/`jaccard_exact` — MinHash similarity signatures: `k` independent seeded minima; Jaccard estimate in permille (error ~ `1/√k`), union mergeable. |
| `zfunc` | `z`/`z_search`/`z_search_bytes`/`borders`/`min_period` — Z-algorithm prefix-match array in `O(n)`: substring search, border enumeration, smallest period. |
| `bellman` | `shortest`/`negative_cycle` — Bellman–Ford single-source paths with signed edges (`O(V·E)`); super-source negative-cycle finder returns the actual cycle vertices. |
| `frac` | `Frac` — normalized `i128` rational (`num`/`den` reduced, `den>0`): exact `+`/`-`/`*`/`÷`/compare/mixed-split; `den==0` clamps, division-by-zero returns `None`. |
| `slide` | `slide_min`/`slide_max` — monotonic-deque sliding-window extrema in `O(n)` — the `segtree` answer compressed to linear when the range slides by one. |
| `lis` | `lis`/`lis_len` — patience-sorting longest increasing subsequence in `O(n log n)`; returns an actual witness, not just the length. |
| `dagsp` | `dag_paths`/`critical_path` — DAG shortest AND longest paths in `O(V+E)` on top of `topo_sort`; `critical_path` returns the critical vertex chain (unbounded-start longest path). |
| `bfprt` | `select`/`median` — median-of-medians `O(n)` deterministic selection: worst-case linear k-th element with no randomness, pivot-of-pivots recursion. |
| `raster` | `line`/`circle`/`fill_polygon` — Bresenham line (reversal-symmetric via canonical direction), midpoint circle, and integer-exact scanline polygon fill; every cell center is classified by a rational crossing count in `i128`. |
| `linrec` | `linrec`/`linrec_mod` — k-th term of a linear recurrence `aₙ = Σ cᵢaₙ₋ᵢ₋₁` in `O(d³ log k)` via companion-matrix exponentiation; exact `i128` (None on overflow) and always-total modular variants. |
| `mcflow` | `FlowNet::min_cost_max_flow` — Edmonds–Karp max flow then negative-cycle canceling via `bellman`: exact min cost at max flow, signed per-unit costs, deterministic by insertion order. |
| `knapsack` | `knapsack_01`/`knapsack_unbounded` — `O(n·W)` loot-under-weight with deterministic witness reconstruction (ties keep earliest items). |
| `coloring` | `dsatur`/`is_proper` — DSATUR graph coloring (saturation → degree → index tie-breaks); exact on bipartite/cycles, strong heuristic elsewhere. |
| `dsurb` | `DsuRollback` — union-find with `snapshot`/`rollback`: hypothetical connectivity queries (`connected` under a tentative merge, then undo). No path compression → `O(log n)` find. |
| `cht` | `LiChao` — min-envelope of lines `y = a·x + b` over a bounded integer domain: `insert` + `query_min` in `O(log X)`, `i128` evaluation. |
| `bwt` | `bwt`/`bwt_inverse` + `mtf_encode`/`mtf_decode` — cyclic Burrows–Wheeler transform (rotation order via `SuffixArray` on the doubled string) and move-to-front coding — the reversible front half of a bzip2-style pipeline before `rle`/`huffman`. |
| `hld` | `Hld` — heavy-light decomposition: `path_vertices`, `path_segments` (`O(log n)` flat ranges for `segtree`/`fenwick`), `subtree_segment` over a `parent[]` tree. |
| `mincut` | `global_min_cut` — Stoer–Wagner `O(n³)` global min cut (weight + one side) without choosing terminals; deterministic lowest-index tie-breaks. |
| `miller` | `is_prime`/`factor` — exact `u64` primality via the 7-base deterministic Miller–Rabin set, sorted factorization by trial division + Brent rho (fixed polynomial schedule). |
| `wavelet` | `WaveletMatrix` — `access`/`rank`/`freq_less`/`range_freq`/`quantile` on `u32` sequences in `O(bits)` — layered stable-partition bitplanes, no floating point. |
| `sam` | `Sam` — suffix automaton: `contains`, `occurrences`, `longest_common`, `distinct_substrings`, `longest_repeated` on an `O(n)`-state structure built by online extension + `finish`. |
| `hamdp` | `tsp_exact` — Held–Karp exact TSP for `n ≤ 16` cities over `u32` weights (`u32::MAX` = absent edge); returns cost plus the lexicographically-smallest optimal tour. |
| `dlx` | `exact_cover` — Algorithm X exact cover over a binary incidence matrix; returns the lexicographically-first sorted row-id solution (`n_cols == 0` → empty cover). |
| `arborescence` | `directed_mst` — Edmonds' minimum-cost arborescence (directed spanning tree rooted at `root`) via cycle contraction; returns total weight plus chosen edge indices. |
| `xorbasis` | `XorBasis` — GF(2) linear basis over `u64` in RREF: `contains`, `max_xor`, `rank`, `kth`-smallest span element; insertion-order-independent canonical form. |
| `eertree` | `Eertree` — palindromic tree over `&[u8]`: `distinct_palindromes`, `palindromic_substring_count`, `occurrences(pat)`, `longest_palindrome` in one online `O(n)` build. |
| `mo` | `mos_order`, `range_distinct` — Mo's offline range queries: block-sorted query permutation plus a sliding-window distinct-count driver. |
| `histrect` | `largest_rectangle`, `maximal_rectangle` — monotonic-stack largest histogram rectangle and running-height maximal all-true submatrix. |
| `stable` | `stable_match`, `is_stable` — Gale–Shapley proposer-optimal stable marriage plus a blocking-pair verifier. |
| `wdsu` | `WeightedDsu` — potential-annotated union-find: `unite(u, v, w)` asserts `pot[v] − pot[u] = w`, contradictions rejected, `diff` answers inside a component. |
| `dominators` | `Dominators` — Cooper–Harvey–Kennedy iterative dominator tree (`idom`, `dominators(v)` chains) plus `frontier` dominance frontiers for control-flow style analysis. |
| `fenwick2d` | `Fenwick2d` — 2-D BIT over a dense `w × h` `i64` grid: `add`, `prefix`, `rect_sum`, `get`, `total` in `O(log w · log h)`. |
| `circulation` | `feasible_circulation` — lower/upper-capacity feasible circulation via super-source/sink reduction over `flow`; returns per-edge flows or `None`. |
| `biconn` | `biconnected_components` — Tarjan edge-stack biconnected decomposition: maximal edge sets sharing a common simple cycle; bridges emerge as singletons. |
| `simhash` | `simhash` / `weighted_simhash` / `hamming` / `near_dupes` — Charikar 64-bit locality-sensitive fingerprints over weighted feature multisets. |
| `gf2` | `add`/`sub`/`mul`/`mul_t`/`inv`/`pow`/`div` + `Tables` — GF(2⁸) field arithmetic over the AES polynomial `0x11B`; the arithmetic layer erasure codes build on. |
| `rsfec` | `ReedSolomon` — Vandermonde Reed–Solomon erasure coding over `gf2`: `encode`, `encode_shards`, `reconstruct` recovers `k` data shards from any `k`-of-`k+m` subset. |
| `fmidx` | `FmIndex` — FM-index over a cyclic BWT: `count`/`locate`/`range` via `C` table + spaced `Occ` checkpoints + full suffix array. |
| `zerobfs` | `zero_one_bfs` / `dial` — linear-ish shortest paths for `{0,1}` and small-cap weights; `Option<Vec<Option<u32>>>` distances, `bellman`-compatible. |
| `dpll` | `solve` — DPLL SAT over CNF: unit propagation, pure-literal elimination, smallest-variable split; canonical models (unset vars = `false`). |
| `intervaltree` | `IntervalTree` — centered interval tree: `stab` (point) and `overlap` (range) queries over `[lo,hi)` spans; `u32` results sorted ascending. |
| `centroid` | `Centroid` — centroid decomposition of a forest: `parent`/`children`/`depth`/`order`/`roots` plus centroid-tree `lca`; depth `<= ceil(log2 n)` guaranteed. |
| `piecetable` | `PieceTable` — editor-style text buffer: immutable `original` + append-only `added` + piece list; `insert`/`delete`/`get`/`to_bytes`. |
| `steiner` | `steiner_tree` — Kou–Markowsky–Berman 2-approx Steiner tree: metric closure -> terminal MST -> path unfolding -> cycle prune. |
| `wal` | `Wal` + `decode` — write-ahead log codec: `[kind|len|crc|payload]` records, Fnv1a checksums, torn-tail-tolerant replay (`Decoded.stopped_at`). |
| `bitap` | `Bitap` — Shift-And bit-parallel search: exact + Hamming-fuzzy (`k` substitutions) over ≤64-byte patterns in one `u64` word per level. |
| `flowfield` | `FlowField` — one-to-all pathfinding: Dijkstra integration field + per-cell direction field; 8-connected, no corner cutting, 2·ortho / 3·diag integer costs. |
| `shunting` | `shunting_yard` + `eval`/`eval_rpn` — infix→postfix + strict `i64` evaluation; truncating `/`/`%`, `None` on overflow, div-by-zero, malformed input. |
| `sat` | `collide`/`overlap` — separating-axis convex collision in `i128`: boundary contact counts, witness = min-overlap axis + projection-unit depth. |
| `buddy` | `Buddy` — binary buddy allocator: sorted lowest-address free lists, eager coalescing, canonical state (no two buddies simultaneously free). |
| `xorfilter` | `XorFilter` — static xor-filter membership: ~0.4% false positives, no false negatives, three-slot XOR lookup (Graf & Lemire). |
| `lru` | `Lru` — least-recently-used cache: canonical (stamp, key) eviction over two BTreeMaps. |
| `vose` | `AliasTable` — Vose's alias method: O(1) weighted sampling, exact integer distribution. |
| `quadtree` | `Quadtree` — bucketed dynamic point index: canonical sorted rect queries, best-first `nearest`. |
| `cartesian` | `Cartesian` — O(n) cartesian tree: heap on values, BST on positions; LCA answers range extrema. |
| `iheap` | `IHeap` — indexed min-heap: key-addressed `set`/`decrease`/`remove`, canonical (priority, key) pop order. |
| `pstree` | `PersistentTree` — chairman persistent segment tree: per-version roots, `kth`/`freq`/`range_count` slices. |
| `crc` | `crc32` / `Crc32` — streaming IEEE CRC-32, chunk-invariant wire integrity. |
| `mcts` | `mcts` — seeded UCB1 tree search over `minimax::Game`, integer-only statistics. |
| `slotmap` | `Slotmap` — generational `u64` handles: stale handles structurally rejected, canonical slot-order entries. |
| `cuckoof` | `CuckooFilter` — deletion-capable membership filter: u8 fingerprints, `h2 = h1 ^ hash(fp)`, bounded kicks. |
| `rans` | `Rans` — rANS entropy codec: normalized power-of-2 table, single-state integer coder approaching the entropy bound. |
| `polylabel` | `polylabel` — pole of inaccessibility: integer B&B maximizing min squared distance to a polygon boundary. |
| `mphf` | `Mphf` — CHD minimal perfect hash: static `n` keys → `[0,n)` bijection via per-bucket displacements. |
| `mis` | `maximal_independent_set` — canonical greedy MIS: ascending-order inclusion, pure function of the edge set. |
| `chacha` | `ChaCha20` — RFC 8439 ChaCha20 keystream: counter-mode streaming XOR cipher, pure state. |
| `sha256` | `Sha256` / `sha256` — FIPS 180-4 SHA-256 digest: incremental writes, canonical padding. |
| `dbscan` | `dbscan` — squared-distance density clustering: canonical index-order expansion, `-1` noise. |
| `kmeans` | `kmeans` — deterministic integer k-means: farthest-point init + Lloyd iterations to fixpoint. |
| `rtree` | `Rtree` — STR bulk-loaded static R-tree: pure-function point index, brute-force-equal queries. |
| `poly1305` / `chacha` | RFC 8439 authenticated-encryption pair — `Poly1305` one-time MAC (5×26-bit DJB limbs, incremental `write`/`finish`) alongside the ChaCha20 keystream module. |
| `veb` / `roaring` | Ordered integer sets: proto van Emde Boas `u32` predecessor/successor (two-level sqrt bitset) and a roaring bitmap (array/bitset containers, sorted iteration, union/intersect/difference/symmetric-difference). |
| `lyndon` / `sosdp` | String canonicalization + lattice algebra — Duval Lyndon factorization, Booth least rotation, subset/superset zeta–Möbius, and OR/AND/XOR convolutions over bitmask tables. |
| `skiplist` / `karatsuba` | Seeded-hash-level deterministic skip list (`u64` ordered set — lane shape is a pure function of the key set) + Karatsuba multi-word multiplication over `u64` limbs. |
| `lsm` / `pgm` | Ordered indexes: log-structured merge index (BTreeMap memtable, frozen sorted runs, tombstone deletes, tiered compaction) and a PGM-style learned index (rational-slope segments, exact ε window search). |
| `aes` | AES-128 block cipher (`Aes128::encrypt`/`decrypt`) — S-box computed via `gf2` inverse + affine transform rather than a stored table; FIPS-197 vectors verified. |
| `fenwickrange` / `vertexcover` | Range-add Fenwick variants (point query + two-BIT range sum over `i64`) and König bipartite minimum vertex cover via `hopcroft_karp` + alternating reachability. |
| `geohash` / `octree` | Spatial coding and 3-D indexing: integer microdegree geohash (encode/decode/cell span/neighbors) and a bucketed octree over `i64` points (sorted range queries, best-first nearest). |
| `base64` | RFC 4648 base64 + base64url strict codec — decode rejects malformed padding and non-alphabet bytes. |
| `siphash` / `hmac` | Keyed digests: SipHash-2-4 streaming PRF (`SipHash`/`siphash`, paper vectors) and RFC 2104 HMAC-SHA256 (`Hmac`/`hmac_sha256`, RFC 4231 vectors). |
| `pairingheap` / `bitonic` | Arena pairing heap with O(1) `meld` and `(prio,key)` canonical pop order; Batcher's bitonic sorting network — a fixed comparator sequence per `n` (data-oblivious, lockstep-safe). |
| `offlinelca` | Tarjan offline LCA — DSU + one DFS answers a whole `(u,v)` query batch in ~`O((n+q)·α)`, matching `lca` semantics including cross-tree/cycle `None`. |
| `elias` / `patricia` | Ordered integer sets: Elias–Fano succinct monotone sequence (`access`/`rank`/`successor` over a sorted `u64` list, unary-gap + verbatim-low encoding) and a crit-bit PATRICIA tree (insert/contains/floor/ceil with sorted-order iteration). |
| `blake2s` | BLAKE2s-256 digest (RFC 7693): streaming `Blake2s` state, keyed-MAC mode without the HMAC construction, official unkeyed/keyed vectors. |
| `rotcal` / `smawk` | Rotating calipers on a convex hull (diameter pair, `Frac` min-width, `Frac` min-area rectangle — no floats) and SMAWK `O(n+m)` row-argmin for totally monotone implicit matrices (Monge-DP machinery). |
| `rope` / `bktree` / `mincircle` / `slopetrick` / `regex` | Text & metric structures: a balanced rope (`O(log n)` insert/remove/split/concat with depth-guard rebuild), a Burkhard–Keller metric tree over `diff::levenshtein` (`within`/`nearest` fuzzy-string queries), Welzl smallest enclosing circle on exact `Frac` points, the slope-trick convex piecewise-linear primitive (`O(log n)` abs/ramp adds, sliding-window `slide`, domain `shift`), and a Thompson-NFA byte regex (`.`, classes, `|`/`?`/`+`/`*`, no backtracking). |
| `cuckoo` / `yfast` | Ordered integer sets: a bounded-kick cuckoo hash table (two-table placement, journal rollback on a failed chain, fixed capacity — no rehash policy to diverge on) and a y-fast–style clustered predecessor trie (rep-ordered buckets that split at their median; `predecessor`/`successor`/`min`/`max` without hashing). |
| `bitboard` / `cyk` / `halfplane` | Board, grammar, and geometry primitives: 8x8 `u64` bitboards (file-masked shifts, dumb7fill sliding attacks for rook/bishop/queen, knight/king/pawn leapers), a CYK recognizer for Chomsky-normal-form grammars over bytes (bitset triangle, `accepts`/`derive`/`cell`), and exact `Frac` half-plane intersection (deque construction, CCW normalized vertices, collinear/dup pruning — `None` for empty, unbounded, or degenerate regions). |
| `radixsort` / `rankselect` | Word-level sorting and bit indexing: LSD radix sort over `u64` (eight stable 8-bit counting passes, plus a stable `(key, payload)` variant) and a Jacobson rank/select bitvector (`rank0/1`, `select0/1` over a static word vector). |
| `debruijn` / `cf` / `earley` | Combinatorics and grammar: de Bruijn `B(k,n)` sequences via the FKM Lyndon-word construction, exact continued fractions (`to_cf`/`convergents`/`best_approx` bounded-denominator rounding), and an Earley chart parser for arbitrary CFGs (ε-rules and mixed-length productions — CYK's CNF restriction lifted). |
| `sais` / `hll` | String indexing and cardinality: SA-IS induced-sorting suffix array (`O(n)` for byte alphabets, where `suffix` uses prefix doubling) and HyperLogLog distinct-count sketch (`p`-bit registers, elementwise-max merge, raw estimate + integer `ln` linear-counting small-range correction — no `f64`). |
| `arith` / `swiss` / `magic` | Coding, hashing, and bitboard tables: a Subbotin carry-less range coder (streaming `encode`/`decode` with caller-supplied frequency models), a SwissTable-style `u64` set (16-slot probe groups, 7-bit `h2` control fingerprints, tombstone deletion, seeded deterministic layout), and magic bitboards (per-square multiply-shift perfect hashes of sliding-piece attack sets, seeded table search, dumb7fill-oracle fallback). |
| `linkcut` / `splay` / `editdist` / `gjk` / `tlsf` | Dynamic trees, text, geometry, and memory: a Link–Cut tree (`link`/`cut`/`connected`/`lca`/`path_min` over a rooted forest — LCA via the access tail), a bottom-up splay BST (self-adjusting, RNG-free amortized balance), Myers' bit-vector Levenshtein (`dist` + `find_leq` approximate-search ends, ≤64-pattern words), an integer 2-D GJK closest-distance between convex polygons (rational `Frac` answers, `overlap`), and a TLSF-style segregated allocator (`alloc`/`free` with coalescing, deterministic lowest-address fit, honest `None` refusal). |
| `sha512` / `ed25519` | Signature-grade crypto: FIPS 180-4 SHA-512 streaming digest (manual BE word loads, 128-bit length field) and RFC 8032 Ed25519 sign/verify (radix-51 field limbs + mod-L scalars, complete Edwards addition, canonicality-rejecting decompress) — the `chacha`/`poly1305`/`aes` layer now covers signatures too. |
| `blossom` / `epa` / `alphahull` | Graphs and geometry: Edmonds' blossom maximum matching on general (non-bipartite) graphs (odd-cycle contraction inside BFS, `O(n³)`), EPA penetration depth between overlapping convex polygons (`Frac`-exact MTV depth² + axis — `gjk`'s overlapping-case companion), and alpha-shape boundaries over `delaunay` (edges of triangles with `circumradius² ≤ α²`, exact `i128` circumradii — α sweeps convex hull → carved cavities). |
| `varint` / `hornsat` / `bigint` / `segbeats` / `ett` | Wire, logic, arithmetic, and dynamic structures: canonical LEB128 + zigzag codec (`encode_u64`/`encode_i64`/`decode_u64`/`decode_i64`/`decode_all` — strict minimal-form rejection: no trailing zero-groups, 10th byte `payload==1` only), Dowling–Gallier linear Horn SAT (`Clause{pos,neg}` + per-variable watch lists — least-model unit propagation), sign-magnitude `BigInt` over u64 limbs (`add`/`sub`/`mul`/`pow`/`cmp`, `to_i128`/`to_u64` with `-(i128::MIN)` handled), segment tree beats (`chmin`/`chmax`/`sum`/`get` — second-maximum/second-minimum ledgers amortize the kinks; reads push because child sums go stale under lazy folds), and an Euler-tour tree (`link`/`cut`/`connected`/`tree_size` — implicit treap of directed half-edge occurrences plus a permanent vertex node per id; connectivity = same treap root via parent climb, no splay exposes). |
| `utf8` / `lazyseg` / `tonelli` / `bsgs` / `dfamin` | Codec, lazy ranges, and finite-field/automaton classics: Höhrmann strict-DFA UTF-8 (`validate`/`check`/`decode`/`decode_lossy`/`encode` + streaming `Decoder` — lossy resync consumes a byte rejected as lead, re-feeds one rejected mid-sequence), the canonical lazy segment tree (`add`/`sum`/`min`/`max`/`get`/`set` — single additive tag, push scales the pending sum by the child's real leaf count `len/2`), Tonelli–Shanks modular square roots (`sqrt_mod`/`is_quadratic_residue` — `p−1 = q·2ˢ` decomposition, sequential non-residue scan, sorted `(lo, p−lo)` pair), baby-step giant-step discrete log (`discrete_log` — `g^{−m} = g^{p−1−m}` needs no inverse helper; zero base resolved before the walk because `f` is only a real inverse for `g ≠ 0`), and Hopcroft DFA minimization (`minimize`/`reachable` — splitter worklist re-queueing only the smaller half, block ids canonicalized to the least member, plus a compact minimized machine that simulates identically). |
| `bspline` / `bmassey` / `xortrie` / `orset` / `lww` | Curves, sequences, and replicated state: integer-exact de Boor B-spline evaluation over `Frac` (`eval` — degenerate spans blend with α=0 rather than skipping the step; the right endpoint `t == u[n+1]` maps to the last non-empty span ≤ n, the left-continuous rule a naive `s = n` clamp breaks at degree 0), Berlekamp–Massey shortest LFSR over GF(p) (`massey` → `C[0]=1` connection polynomial, `holds` verifier, exhaustive `min_complexity` oracle), a bitwise xor trie over u64 (`insert`/`remove`/`contains` multiplicities, `max_xor`/`min_xor`, `max_xor_pair` in `O(n·64)` with canonical `(lo,hi)` dedup — `len` counts live multiplicities), an add-wins observed-remove set CRDT (`add`/`remove`/`contains`/`values`/`merge` — removes cover only observed dots so concurrent adds always survive; `remove` reports whether a live dot existed), and an LWW-element-set CRDT (`add`/`remove`/`contains`/`added_since`/`merge` — the `(clock, replica)` stamp winner decides each element's fate, ties resolve toward remove: orset's dual where an unseen concurrent remove can still win by clock). |
| `sieve` / `grundy` / `gapbuffer` / `robin` / `winnow` | Number theory, game math, and editor internals: a linear SPF sieve plus Eratosthenes and segmented primes (`spf_sieve`/`factor`/`is_prime_table`/`factor_map`/`primes_up_to`/`Primes{phi,tau,sigma}`/`primes_between` — segmented marking clamps `ceil(lo/p)·p` to `p^2`), Sprague–Grundy impartial-game numbers (`mex`/`take_away`/`position_grundy`/`nim_sum`/`winning_move`/`losing`/`detect_period` — a reported period is guaranteed only while the last `memory` cells verified periodic), an Emacs-style gap buffer over `Vec<u8>` (contiguous gap, `move_to` via `copy_within`, `insert`/`insert_byte`/`delete_before`/`delete_after` returning the actual counts), a Robin Hood open-addressing set over u64 (probe-length stealing on insert, backward-shift delete with no tombstones, `max_probe_len`/`total_probe_len` diagnostics, grow at 0.75 with slot-order rehash), and winnowing document fingerprints (`kgram_hashes`/`winnow`/`fingerprint`/`similarity` — every window contributes its rightmost minimum, so a shared run of ≥ k+w−1 bytes must surface a shared hash). |
| `scapegoat` / `leftist` / `beam` / `perceptron` / `saddleback` | Self-tuning structures and search: an α weight-balanced scapegoat tree (insert finds the lowest ancestor with `4·size(child) > 3·size(node)` and median-rebuilds it; deletes let imbalance drift until `len < α·max_size` fires a whole-tree rebuild — the per-node α invariant is only guaranteed post-insert), a leftist heap (`merge`-only core on the `O(log n)` right spine, rank = null-path length, `from_slice` pairwise-meld `O(n)`), deterministic beam search (rank by `(score, generation order)`, parent-link path reconstruction, plus `beam_moves` over `minimax::Game`), an integer perceptron (`i128` score accumulation, saturating `w += y·x` updates, one-vs-rest `OvrPerceptron` — Novikoff convergence verified by update-trace oracle), and saddleback search in a row+column sorted matrix (top-right walk drops a row or column per step, `O(r+c)`, ragged cells beyond `m[0].len()` ignored). |
| `avltree` / `bandit` / `zobrist` / `rsa` / `json` | Balanced trees, bandits, and codecs: a height-balanced AVL tree (rotations restore `|h(l) - h(r)| <= 1` on every mutation — a `BTreeSet` shadow audit runs the invariant after every op), deterministic multi-armed bandits (UCB1 in Q8 fixed point — `mean·256 + isqrt(2·log2(total)·SCALE²·256/pulls)` — plus seeded ε-greedy, all replayable), incremental Zobrist board hashing (XOR `toggle` gives exact undo — `hash == rehash(occupied)` verified every step), textbook RSA over `BigInt` (deterministic keygen via seeded probable-prime search, binary long-division `rem`/`modpow`/`modinv`/Miller–Rabin since `BigInt` has no division — *no padding, not wire-grade crypto*), and a strict integer-subset JSON parser (RFC 8259 minus floats, surrogate-pair escapes, canonical `render` with sorted keys — `parse(render(x)) == x`). |
| `sufftree` / `redblack` / `apsp` / `pagerank` / `automaton` | Text trees, graph metrics, and finite machines: Ukkonen's online suffix tree (`contains`/`occurrences`/`count`/`longest_repeat` — an explicit `SENT` terminator gives every suffix its own leaf; active point + suffix links + skip/count walks), a CLRS red-black BST over `u64` (arena nodes, parent+orientation tracking for the NIL sentinel during delete-fixup; `check()` audits BST order, no red-red, equal black height — `BTreeSet` shadow oracle), all-pairs shortest paths (`floyd_warshall` + `johnson` — i64 edges, i128 internals, Johnson re-weights via `bellman::shortest` potentials so `w' >= 0`, negative cycles detected), integer PageRank in Q32 (`SCALE = 1<<32`, teleport + dangling-share distribution, all-floor semantics, honest `converged` flag), and an NFA→DFA toolkit (Thompson builders + subset construction + `complement(alphabet)`/`intersect`/`minimize` delegating to `dfamin` — `complete()` fills only missing transitions via `entry().or_insert`). |
| `aastree` / `lz4` / `christofides` / `sha3` / `minkowski` | Balanced trees, compression, TSP, hashing, and geometry: an AA tree (Arne Andersson's two-invariant red-black — `level(t) == level(left) + 1` with NIL counted as 0; delete-unwind = `decrease_level` then skew×3 + split×2 — a BTreeSet shadow plus an in-order + level audit on every op), an LZ4 block codec (greedy 4-byte hash parse, `u16` window offsets, nibble+255-extension lengths, strict decode: offset >= 1, literals-only tail, overlapping copies decoded byte-wise), Christofides' 1.5-approximate metric TSP (Prim MST with `(cost, vertex)` tie-breaks -> odd-degree set -> min-weight perfect matching via subset DP for <= 20 odds else sorted greedy -> multigraph Euler via `euler::euler_walk` -> shortcut to a canonical permutation), Keccak-f[1600] (25 u64 lanes, theta/rho/pi/chi/iota x24; SHA3-256/512 domain `0x06`, SHAKE128/256 `0x1F`, pad10*1, `Digest256` streaming whose squeeze keeps its rate position across calls), and convex Minkowski sums (CCW canonicalization from the lowest `(y, x)` vertex, edge-vector merge in angular order `O(n+m)`, `diff(a,b) = sum(a, -b)` so `collide` is a point-in-polygon query on the C-obstacle — brute pair-sum hull oracle). |
| `shamir` / `postman` / `fst` / `fountain` / `edt` | Threshold crypto, route inspection, dictionaries, erasure codes, and distance fields: Shamir's (k,n) scheme over GF(p) (seeded coefficients -> eval at x=1..n -> Lagrange at 0; share swaps provably corrupt the secret), Chinese postman (odd-degree set -> `bellman::shortest` metric closure -> min-weight matching via a `free`-parameterized subset DP — `free=2` yields the open-trail endpoints in one pass; `i128::MAX/4` sentinel since plain `i128::MAX` overflows on any positive add), a minimal acyclic DFA dictionary (sorted word set -> trie -> bottom-up hash-consing register = unique minimal automaton; root swapped back to state 0), an LT fountain codec (robust-soliton degree with `R = sqrt(k)*ln(2k)/4` — the `c=1/10` canonical constant degenerates to `R=1` at small k and reverts to ideal soliton, so we use `c=1/4`; neighborhoods are pure `(k,i,seed)` functions over a partial Fisher-Yates; BP peeling returns `None` on coverage stalls), and Felzenszwalb-Huttenlocher squared EDT (two 1-D lower-envelope-of-parabolas passes, breakpoints kept as `(num,den)` rationals — the -inf sentinel must be `i64::MIN`, not `i128::MAX/4`, or `zn*den` overflows i128). |
| `bplus` / `bentley` / `comb` / `gcm` / `polyclip` | Ordered indexes, sweeps, combinatorics, AEAD, and polygon ops: a B+ tree ordered map `u64 -> u64` (copy-up leaf splits vs move-up internal splits — the separator invariant is "smallest key of the right subtree", machine-audited by `check()`; leaf-first-key deletions propagate via a `fix_sep` ancestor walk), a Bentley-Ottmann intersection sweep (BTreeMap event queue, `(y at x, slope)` re-sort makes concurrent-at-p segments adjacent; verticals never enter status — they pair-test against every involved set for their whole x-line; collinear overlaps report shared endpoints only), combinatorial rank/unrank (exact `choose128` via the `acc = C(n-k+i, i)` invariant — every division exact, no gcd passes; lexicographic combinadics + `next_comb`), AES-128-GCM AEAD over `aes` (bit-serial GHASH with `R = 0xE1<<120`, accumulator *chains* across aad and ct — separate-hash XOR composition is a spec violation; NIST vectors + pure-Python cross-verified), and Sutherland-Hodgman polygon clipping in exact `Frac` (clipper winding normalized via the i128 shoelace sign; intersection parameter `t = cross(cd, a-s)/cross(cd, sd)` — the sign flipped formula was caught by an empty-clip regression). |
| `clique` / `dtw` / `mmheap` / `mstree` / `pathcover` | Enumeration, elastic matching, and heap variants: Bron-Kerbosch maximal cliques over `u64` adjacency masks (Tomita pivot on `P \\ N(u)` maximizes `|P \cap N(u)|`; sorted canonical output), exact-i64 dynamic time warping (`distance`, Sakoe-Chiba `distance_windowed`, `path` recovery — border cells stay INF since an exhausted prefix cannot align), a min-max heap (`push`/`pop_min`/`pop_max`, alternating levels, both ends O(1) — `pop_max` skips the move when the max occupies the tail slot), a merge-sort tree for static range counting `O(log^2 n)` (recursive mid-split layout — a size-2n heap layout is power-of-2 `n` only), and DAG minimum path cover via bipartite matching (`n - |matching|` chains, `None` on cycles, canonical smallest-first Kahn). |
| `jps` / `goap` / `btree` / `verlet` / `neural` / `softbody` / `vnoise` | Game-AI planning and integer fields: Jump Point Search over `&[u64]` grids (`find` — uniform-cost over jump points with natural + forced neighbors; corner-touching is part of the paper's pruning lemmas, a strict no-corner-cut rule silently changes reachability), a goal-oriented action planner (`plan` — bitmask-world Dijkstra keyed `(cost, seq, state)` so the lex-min plan is a pure function), behavior trees with resume semantics (`tick` — sequences/selectors remember the Running child in per-node `mem`, Conditions map Running→Failure), integer Verlet integration (`World::step` — Jakobsen distance-constraint relaxation in `Fixed`; undamped runs conserve energy so links oscillate through equilibrium, damping is what converges), fixed-point feed-forward neural inference (`Network`/`Layer` — exact integer accumulation and saturating activations, integer-only SafeTensors F32 quantization for PyTorch-layout `Linear` checkpoints, plus seeded `(1 + λ)` mutation/selection through `mutate_network`/`evolve_generation` so policy search itself can replay bit-for-bit), neural surrogate soft bodies (`SoftBody`/`Muscle`/`CollisionPlane`/`CollisionCircle`/`CollisionCapsule`/`CollisionShape` — Verlet particles plus muscles whose actuated rest lengths are driven by a fixed centroid/velocity/strain sensor layout, with deterministic static half-plane floors/walls/slopes, solid disks, finite rods, rounded platforms, friction, opt-in body-wide contact sensing, and distributed per-muscle endpoint tactile sensing across mixed shapes; `DetHash` makes closed-loop replay auditable), and integer value noise + fBm (`Noise2` — seeded SplitMix64 lattice hashes, smootherstep bilinear interpolation, arithmetic-shift cell flooring is negative-coordinate safe). |
| `bdd` / `simplex` / `peg` / `radixheap` / `life` | Logic, LP, parsing, heaps, automata: reduced ordered binary decision diagrams (`Bdd` — hash-consed `(var,lo,hi)` unique table + memoized Shannon `apply`, so equal formulas share node ids), an exact-rational two-phase simplex LP solver (`maximize` — `Frac` tableau with Bland's smallest-index entering/leaving rule, so termination is a theorem and the pivot trace is deterministic), a packrat PEG parser (`parse`/`parse_full` — `(rule,pos)` memoized ordered choice with a left-recursion guard and a no-progress break in `Star`/`Plus`), a monotone radix heap (`RadixHeap` — `msb(key XOR last)` bucketing, not `bit_len(key − last)`: under subtraction a stale bucket can hide a smaller key below the scan frontier), and sparse B3/S23 Life (`World` — the `BTreeSet` live set IS the canonical state, neighbor counts in one sorted pass). |
| `fibheap` / `halton` / `dihedral` / `turnpike` / `kpaths` | Heaps, sampling, symmetry, reconstruction, path enumeration: a Fibonacci heap over an arena (`FibHeap` — circular sibling rings, cut-and-cascade `decrease_key`, degree consolidation on `pop`, canonical `(key, seq)` FIFO ties; a `live` bit guards stale handles), Halton low-discrepancy points (`radical_inverse`/`Halton` — exact `Frac` digit reversal, `b`-base stratification verified as a property test, Iterator impl), the dihedral group `D4` (`D4::{apply,compose,inverse}` — `(swap, sx, sy)` closed form, the whole 8×8 Cayley table oracle-checked against pointwise application), Skiena's turnpike backtracking (`reconstruct` — `n(n−1)/2`-count inference, multiset `need` checks are *multiplicity-aware*, DFS-first is deterministic, `canonical_turnpike` folds reflections), and Yen's k-shortest loopless paths (`yen` — spur deviations over a canonical `(cost, path)` candidate heap; equal-cost tie order is implementation-defined, the contract is the k smallest costs). |
| `fps` / `rectunion` / `intervalgraph` / `stirling` / `onion` | Formal power series, sweeps, scheduling, combinatorics, and nested hulls: a GF(998244353) FPS kit (`inv`/`log`/`exp`/`pow` — Newton iterations that must double a *tracked degree* `m`, not `g.len()`: a trailing-zero product shrinks `norm`'d `g` and the naive loop stalls forever — the oracle caught it as a timeout, the fix is `m = min(2m, n)` driving), union rectangle area (`union_area` — x-sweep events, per-slab y-interval union recomputed in `O(n²)`, `i128` output), interval-graph scheduling (`max_independent_set` earliest-finish, `min_rooms` sweep depth = chromatic number, `weighted_select` `O(n log n)` DP with canonical predecessor links — degenerate `[s,s)` items are unselectable everywhere), Stirling numbers mod p (`s1`/`us1`/`s2`/`bell`/`falling_coeffs` — signed first-kind verified by enumerating every permutation's cycle count via `perm::unrank`, second kind by the closed `1/k!·Σ(−1)^j C(k,j)(k−j)^n` form), and convex-onion layers (`onion_layers` — a point *on* a hull edge is not a hull vertex, so it survives its peel and can surface as its own degenerate layer). |
| `karp` / `hirschberg` / `matchain` / `seamcarve` / `ost` | Cycle means, alignments, DP orders, carving, and rank lookups: Karp minimum mean cycle (`min_mean_cycle` — `min_v max_k (dp[n][v]−dp[k][v])/(n−k)` over length-k walks; the returned cycle is the first repeat of the full n-edge backtrack — trimming only the suffix finds a walk, not a cycle), Hirschberg linear-space global alignment (`align` — mid-split `L[j]+R[n−j]` recursion, `O(min)` rows of space, leftmost-split canonical script that `apply`-replays to `b`), matrix-chain order (`order` — `O(n³)` DP with leftmost-argmin split table, postorder `Step` list), seam carving (`energy`/`find_vseam`/`remove_vseam` — squared one-sided-gradient energy, DP with leftmost ties, malformed seams rejected not clamped), and a deterministic order-statistic treap (`Ost` — priority is `splitmix64(seed⊕mix(key))`, so shape is a pure function of the key set; `select`/`rank`/`lower_bound` walk subtree sizes). |
| `kkpart` / `xfast` / `seglazy` / `tunstall` / `ortho` | Partitioning, predecessor sets, beats+lazy, phrase codes, and exact QR: Karmarkar–Karp differencing (`partition` — residual heap carries `(plus, minus)` index masks so the returned bound is a concrete achievable partition, hence `d ≥ optimal` by construction), an x-fast trie (`Xfast` — 65 level tables of prefix→`(min,max)` leaf bounds, binary search on levels finds the divergence node in `O(log U)`, leaves double as the `BTreeSet` oracle), lazy segment-tree beats (`SegLazy` — `add`/`chmin`/`chmax`/`sum`: `push` must replay the pending add into children *before* clamping them to parent extrema, else a stale-low child gets clamped against the pre-add ceiling), Tunstall variable-to-fixed codes (`Tunstall` — greedy max-probability leaf expansion to `2ᵏ`, probabilities compared exactly via `BigInt` cross-multiplication so no overflow can bias the greedy choice; DFS-order canonical codewords), and exact Gram–Schmidt QR (`qr` over `Frac` — orthogonal-but-unnormalized `Q` with `QᵀQ = diag`, unit-diagonal `R`, `A = Q·R` exactly; dependent columns return the zero vector). |
| `ratbezier` / `polya` / `minq` / `ssw` / `ternary` | Weighted curves, orbit counting, monotone queues, local alignment, and unimodal search: rational Bézier evaluation (`eval`/`eval_deriv` — homogeneous de Casteljau on `(w·x, w·y, w)` lifts divided back exactly, so every point on a NURBS-style curve is a `Frac` pair; derivative via the degree-1 difference curve and the quotient rule), Pólya/Burnside orbit counts (`burnside`/`necklaces`/`bracelets` — `#orbits = (1/|G|)·Σk^{cycles(g)}` over `BigInt`, with exact limb-wise division by `|G|`; `necklaces(4,3) = 24`, `bracelets(6,2) = 13`), a minimum queue (`MinQueue`/`MinStack` — each stack slot carries its running min so `pop`/`min` are `O(1)` amortized; the `in→out` pour rebuilds out's minima in one pass), Smith–Waterman local alignment (`local` — 0-floor restart cells, earliest-`i`-then-`j` canonical winner cell, traceback to the restart for exact witness ranges; oracle = max over all substring pairs of the global NW score), and discrete ternary search (`argmin_seq`/`argmin_domain` — the contract is *strict* unimodality: on a flat staircase like `11,11,8` an equality probe cannot confine the argmin to either side, so the tail window is evaluated exhaustively and the result is checked against a global-min scan — `None` rather than a silent wrong index). |
| `ec` / `adic` / `gray` / `partitions` / `chrompoly` | Elliptic curves, p-adic arithmetic, Gray codes, partition numbers, and chromatic counting: affine GF(p) curve points (`Curve::add`/`double`/`neg`/`mul` — chord-tangent law over `i128` intermediates, `on_curve` precondition explicit; `p < 5` or non-field use is rejected honestly), truncated p-adic integers (`Adic` — exact `add`/`sub`/`mul`/`neg` mod `pᵏ`, `inv`/`div` for gcd-units with composite `p` handled correctly, `val` the p-adic valuation, `lift`/`trunc` between precisions), binary-reflected Gray codes (`to_gray`/`from_gray`/`sequence`/`SubsetWalk` — one-bit-step subset traversal that also reports *which* bit flipped), integer partitions (`count` via Euler pentagonal over `BigInt`, `count_bounded`/`count_distinct` DP triangles shadowing it — including Euler's theorem distinct-parts = odd-parts checked both ways, `enumerate` in descending-lex order), and exact chromatic counting (`count`/`count_poly`/`chromatic` — deletion–contraction `P(G)=P(G−e)−P(G/e)` over `BigInt`, verified against brute `kⁿ` enumeration and the C₄ closed form). |
| `pell` / `farey` / `mobius` / `jacobi` / `egypt` | Pell equations, Farey sequences, Möbius inversion, the Kronecker symbol, and Egyptian fractions: `pell` solves `x² − d·y² = ±1` exactly (`surd_cf` — the `(m,d,a)` CF recurrence for `√d`, `solve`/`negative`/`power` over `BigInt` convergents; the d = 61 fundamental (1766319049, 226153980) and OEIS fundamentals verified), `farey` generates `F_n` by the one-step next-term recurrence (`farey`/`neighbor`/`stern_brocot` paths + `floor_sum`, the ACL lattice-count primitive over `u128`, oracle-checked by direct summation), `mobius` is divisor-lattice algebra (`mu_sieve` linear sieve + single `mu` via SPF, `convolve`/`invert` Dirichlet convolution/inversion, `coprime_count` inclusion–exclusion, `sigma_sum`; `f ∗ μ` recovers f exactly in a 200-case roundtrip), `jacobi` computes `(a|n)` for all integers by binary reciprocity (verified against the Euler criterion `a^((p−1)/2) mod p` on 4000 random prime cases and multiplicativity `(a|mn) = (a|m)(a|n)`), and `egypt` decomposes proper `Frac`s into distinct unit fractions Fibonacci–Sylvester greedily with the numerator-descent invariant as the termination proof. |
| `lucas` / `frobenius` / `josephus` / `bernoulli` / `eulerian` | Classical discrete math: `lucas` computes `(U_k, V_k)` Lucas sequences exactly in `i128` plus a fast-doubling mod variant (`lucas_mod` returns `(U,V,Qᵏ)` mod odd `m` — halving is driven by the residue's parity, verified by the `V²−D·U²=4Qⁿ` identity and scan-vs-doubling on 3000 cases), `frobenius` solves the coin problem via min-residue Dijkstra (`dist[r]` = smallest representable `≡ r mod m`, `g = max dist − m`; Sylvester's `ab−a−b` and a DP oracle cross-checked, McNuggets = 43), `josephus` gives `J(n,k)` by the `O(n)` recurrence, the `2l` closed form for `k=2`, and the full elimination order in `O(n log n)` through the order-statistic treap (brute `Vec` oracle on 400 cases), `bernoulli` computes `Bₙ` exactly by Akiyama–Tanigawa over `Frac` plus Faulhaber power sums (direct-sum oracle, `B_{2k+1}=0`, the generating recurrence all verified), and `eulerian` computes `⟨n k⟩` over `BigInt` and enumerates descents-k permutations (row-sum `n!`, Worpitzky identity, enumeration length all checked). |
| `catalan` / `derange` / `zeckendorf` / `digit` / `hanoi` | Combinatorial counting + generation: `catalan` is the `BigInt` Catalan family (`binomial` exact, `catalan` recurrence, `ballot` numbers `(a−b)/(a+b)·C(a+b,a)`, `dyck` balanced-string generation — count = `C_n`, all validity + uniqueness checked), `derange` computes derangements `!n` and rencontres numbers `R(n,k)` over `BigInt` plus full enumeration (row-sum `n!` and fixed-point histograms oracle-checked), `zeckendorf` is greedy Zeckendorf Fibonacci representation with `decode`/`is_zeckendorf` (existence AND uniqueness both oracle-verified by non-adjacent-subset enumeration), `digit` does digit DP counting `x ∈ [0,n]` by digit properties (`count_avoid_digit`, `count_digit_sum` — the `started` flag keeps leading zeros from counting as digits; brute oracles to n ≤ 20,000), and `hanoi` produces the optimal `2ⁿ−1` move list, `move_at(k)` pointwise through the `2ⁿ⁻¹−1` split (the `ctz(k+1)` disk characterization verified), and `state` peg assignments after `k` moves — a full legality simulation checks every move. |
| `imptreap` / `meetmid` / `modlin` / `veb3` / `bigedit` | Sequences and frontier structures: implicit-key treap `O(log n)` insert/remove/reverse with lazy flags (arena nodes, seeded priorities — `get` accumulates flip parity down the descent), meet-in-the-middle subset search `O(2^(n/2)·n)` with index witnesses, GF(p) linear algebra (`rref`, `solve`, `rank`, nullspace over `u64` residues), a recursively-structured van Emde Boas `O(log log U)` predecessor/successor set (leaf masks + summary/cluster recursion — min lives outside clusters, the missing-predecessor fallback), and multi-word Myers edit distance for patterns beyond 64 bytes (`⌈m/64⌉`-word carry chaining in the `(Eq&Pv)+Pv` add and the `Ph`/`Mh` left-shifts). |
| `voronoi` / `delaunay` | Exact nearest-seed partition (`voronoi_partition`, `voronoi_flood` through passable terrain), `mst_edges` / `mst_edges_over` (Kruskal MST over a complete or restricted graph), and integer-exact Delaunay triangulation (`delaunay`, `delaunay_edges`) — scatter → territory → connectivity. |
| `steer` / `reroot` / `pbs` / `crdt` / `quat` | Movement, trees, offline search, replicated state, and 3D rotation: Reynolds steering behaviors (`seek`/`flee`/`arrive`/`pursue`/`evade`/`wander`/`separation`/`combine` — force = desired − velocity truncated to `max_force`, all `Fixed`; wander jitters off `SplitMix64`), reroot DP over a tree (`reroot` — the generic `merge`/`lift` monoid pattern; distance sums need a `(sum, count)` pair so the lift adds subtree size, while `+1` lifts only fit max-type aggregates like eccentricity — a degenerate-monoid test caught the distinction), parallel binary search (`parallel_binary_search` — rebuilds `ctx` per pass so `apply` needs no inverse; the contract is monotone predicates, and a non-firing query resolves to `None` by a final check at `t = lo`), CRDTs (`GCounter`/`PNCounter`/`TwoPhaseSet`/`GSet` — joins are commutative-associative-idempotent by construction: elementwise max for counters, union plus sticky tombstones for sets; remove wins *forever* since re-adds would need tagged elements), and fixed-point quaternions (`Quat` — Hamilton `mul`, Cayley `v + 2·(q⃗ × (q⃗×v + w·v))` rotate, `between` with a largest-perpendicular fallback at ~180°, `nlerp` with hemisphere flip; no `slerp` — there is no `acos`, stated in the docs). |
| `catmull` / `viterbi` / `spring` / `pid` / `kalman` / `gnoise` | Curves, decoding, and control/estimation on `Fixed`: Catmull-Rom & Hermite splines (`catmull_rom`, `hermite`, `sample` with mirrored phantom endpoints, `centripetal_sample` — the Barry–Goldman 3-lerp pyramid over √|Δ| knots, so clustered control points can't pinch loops; exact `i128` basis arithmetic), integer Viterbi decoding (`viterbi`/`viterbi_cost` — additive-cost HMM most-likely path, `O(T·S²)` DP with smaller-predecessor tie-break for replay stability), exact critically damped spring (`spring::step`/`Spring` — the closed-form `(Δ + (v₀+ωΔ)t)e^{−ωt}` in `Fixed::exp`, frame-rate independent, no overshoot; SmoothDamp without Unity's rational `exp` approximation), discrete PID (`Pid` — derivative-on-measurement so setpoint steps don't kick, clamped-integral anti-windup, output clamp), scalar Kalman (`Kalman` — predict/update with `K = P/(P+R)`; `r = 0` sensors are trusted exactly), and Perlin gradient noise (`perlin2`/`fbm2` — zero at every lattice point, quintic `6t⁵−15t⁴+10t³` fade, corner-hash gradient selection — the smooth-field gap `noise` value/fbm couldn't fill). |
| `ray` / `funnel` / `affine` / `hmm` / `roots` / `glob` | Geometry queries, path smoothing, transforms, sequence inference, numerics, and matching: analytic ray queries (`hit_aabb` slab, `hit_circle` half-coefficient quadratic, `hit_segment`/`hit_polygon` cross-product `t` — the continuous counterpart to `geometry`'s grid DDA), funnel string-pulling (`funnel` — Mononen's simple funnel over a `(left, right)` portal channel, `O(n)` apex-restart scan; portal gates may be crossed freely, walls never), 2-D affine matrices (`Affine` — `[a b c; d e f; 0 0 1]` translate/rotate/scale/shear, `then` composition, adjugate `invert`), scaled HMM forward-backward (`hmm::forward`/`backward`/`posterior`/`log_likelihood` — Rabiner's `c_t` scaling so long observation runs don't underflow; `viterbi` gives the best path, this gives the marginals), fixed-budget scalar root finders (`roots::bisect`/`secant`/`newton` — replay-stable iteration counts, no tolerance loops), and bytewise glob matching (`glob_match` — `*`/`?`/`[a-z]`/`[!x]`/`\` escapes, two-pointer star-backtrack). |
| `sobol` / `biquad` / `ccl` / `sap` / `pchip` / `align` | Quasi-random sampling, filtering, image analysis, broadphase, interpolation, and sequence alignment: Sobol' direction numbers (`sobol2`/`Sobol2` — a true `(0,2)`-sequence with Joe–Kuo initial `m = 1, 3`, verified by 4-block quadrant and 16-block 4×4 stratification; the `m = 1, 1` shortcut breaks the net property and casual tests miss it), RBJ biquad IIR (`Biquad::lowpass`/`highpass`/`bandpass`/`notch` — cookbook coefficients normalized by `a₀`, Direct-Form-I state, replayable bit-exact), two-pass connected-component labeling (`label4`/`label8` — union-find over provisional labels with raster-compacted final ids; `areas`/`bboxes`/`cells` accessors), sweep-and-prune broadphase (`sap::pairs` — min-x sort + active-list prune, positive-area overlap only so touching edges and zero-area boxes report nothing, `O(n log n + k)` with sorted output), Fritsch–Carlson monotone cubic (`Pchip` — weighted-harmonic-mean knot tangents with sign-flip zeroing and the 3×-secant endpoint cap; Hermite-basis `eval`, flat extrapolation, no spline overshoot on steps), and pairwise sequence alignment (`needleman_wunsch`/`smith_waterman` — integer-score DP + op traceback `=`/`X`/`I`/`D` with fixed diagonal-first tie-break; `editdist` gives the number, this gives the alignment). |
| `lcp` / `worley` / `swept` / `kdf` / `csv` / `ulid` / `aead` | String-structure companions, procedural texture, continuous collision, key derivation, tabular data, sortable IDs, and authenticated encryption: Kasai LCP array over `sais` (`kasai` — `O(n)` rank-array walk; `longest_repeated`, `distinct_substrings`, `longest_common` via a separator splicing trick), Worley/cellular noise (`worley`/`worley_edge` — avalanche-hash feature points, 3×3 neighborhood F1/F2 Euclidean distances, Lipschitz-bounded `Fixed` field), swept AABB continuous collision (`swept_aabb` — Minkowski-expanded slab intervals with exact `Frac` entry/exit times; catches tunneling a discrete overlap can never see, plus a contact normal and truncation-toward-start contact position), PBKDF2 + HKDF (`pbkdf2`/`hkdf_extract`/`hkdf_expand` — RFC 2898/5869 over `hmac_sha256`; HKDF caps at the spec's 255·32 output), RFC 4180 CSV (`parse`/`parse_str`/`emit` — quoted fields, `""` escapes, `CRLF`/`LF`/`CR` endings, lazy-quote junk kept verbatim; `emit` round-trips exactly), ULIDs (`ulid`/`decode`/`Ulid` — 48-bit ms + 80-bit rand in Crockford Base32, lexicographically sortable, seeded monotonic generator that increments `rand` within one timestamp and spills into the clock on overflow), and ChaCha20-Poly1305 AEAD (`seal`/`open` — RFC 8439 construction over `ChaCha20` + `poly1305`; any tampered bit or wrong context returns `None`, never garbled plaintext). |
| `otsu` / `integral` / `pcg` / `jaro` / `md5` / `poisson` / `semver` | Image analysis, pseudo-randomness, string metrics, legacy checksums, blue-noise placement, and version algebra: Otsu automatic threshold (`otsu_threshold` — exact-rational between-class variance maximized over the 256-bin histogram, first-maximizer convention so `pixel > t` is foreground; `threshold_image`/`binarize`), summed-area tables (`Sat` — `(w+1)×(h+1)` zero-border integral image; `sum_rect` rectangle sums in `O(1)` via the `A+D−B−C` inclusion order that can't underflow `u64`, `mean_rect`/`box_mean`/`total`/`dims` — the `ccl`/`worley` raster family companion), PCG PRNG (`Pcg` — O'Neill's permuted congruential `XSH-RR` output over the standard `6364136223846793005` multiplier; canonical seed/sequence ordering, `next_bounded` Lemire multiply-shift — the deterministic sibling of `SplitMix64`/`rng_xoshiro`), Jaro–Winkler similarity (`jaro`/`jaro_winkler` — exact `Fixed` rational of the window-match/transposition formula, winkler prefix boost gated at `j > 7/10` — a different distance family than `editdist`'s Levenshtein or `fuzzy`'s subsequence score), MD5 (`md5` — RFC 1321 little-endian-word digest; compatibility checksum, not crypto), Bridson Poisson-disk sampling (`poisson_disk` — seeded `Pcg` ring darts around an active list with `r/√2` grid acceleration; every pair `≥ min_dist`, blue-noise density where `sobol`'s low discrepancy doesn't enforce separation), and SemVer 2.0 (`SemVer::parse`/`Ord` — strict-spec parse with leading-zero/empty-identifier rejection, numeric<alphanumeric pre-release ordering, build metadata retained but ordering-ignored; `satisfies_caret`/`satisfies_tilde` npm-style ranges). |
| `kcore` / `otp` / `anneal` / `soundex` / `bm25` / `mdp` / `rsync` | Graph cores, one-time passwords, metaheuristics, phonetic codes, IR ranking, planning, and byte-stream sync: Batagelj–Zaversnik k-core decomposition (`coreness`/`degeneracy` — bucket-sorted peeling `O(n+m)`, adjacency-driven), RFC 4226/6238 HOTP/TOTP (`hotp`/`totp` — private SHA-1+HMAC inside the module so the published vectors verify verbatim, dynamic-truncation `DT`, digits clamped 1–9), simulated annealing (`anneal` — geometric `ln`-space cooling `t0→t1`, `SplitMix64` Boltzmann acceptance in `Fixed::exp`, keep-the-best return — the kit's first metaheuristic), refined Soundex (`soundex`/`soundex_eq` — NARA grouping with the first letter's code seeding the run, H/W transparent, vowels resetting — Pfister→P236), Okapi BM25 (`Bm25` — `idf` over the exact rational `(2N+2)/(2df+1)` through `Fixed::ln`, `Fixed` tf-saturation and length normalisation, deterministic index-tie ordering — the first IR ranking primitive), finite-MDP solvers (`value_iteration`/`policy_iteration` — Bellman `max_a Σ p·(r+γV)` in `Fixed`, explicit sweep budgets for replay stability, the control sibling of `hmm`/`kalman`), and rsync-style byte deltas (`signature`/`delta`/`apply` — rolling a/b weak sum + MD5 strong confirm, `Lit`/`Copy` op stream; the raw-byte counterpart to `delta`'s map-level diffs). |
| `dual` / `qlearn` / `porter` / `dither` / `goertzel` / `qoi` / `civil` | Automatic differentiation, reinforcement learning, stemming, halftoning, tone detection, image codec, and calendar arithmetic: forward-mode dual numbers (`Dual` — value+derivative pairs over `Fixed` with `mul`/`div`/`powi`/`exp`/`ln`/`sqrt`/`sin`/`cos` chain rules; the differentiation substrate `roots`/`pid` callers can compose), tabular RL (`QLearn` — ε-greedy `select`, off-policy `update` bootstrapping `max Q'`, on-policy `update_sarsa`; the learned sibling of `mdp`'s planner), Porter 1980 stemming (`stem` — all five steps with the `m` measure, `*v*`/`*d`/`*o` conditions; ~60 canonical final outputs verified, e.g. `relational`→`relat` since step 4 also cuts `-al`), grayscale halftoning (`bayer`/`ordered`/`floyd_steinberg` — 4×4/8×8 Bayer thresholds, FS error diffusion whose feedback uses the *clamped* pixel so pathological fields can't diverge — the `otsu`/`ccl` raster family), Goertzel single-bin power + DTMF (`power`/`power_fixed`/`dtmf` — i64-raw recurrence since resonant sums overflow `i32`, twist check rejects lone tones; all 16 keypad digits verified), the QOI image codec (`encode`/`decode` — run/index/diff/luma/literal ops, 62-run cap, index hashing, truncated-stream `None`), and Hinnant civil-calendar arithmetic (`days_from_civil`/`civil_from_days`/`weekday`/`weekday_iso`/`is_leap`/`days_in_month` — era-floored inverses, exact for years below 1970; the `cron` time family's date substrate). |
| `jwt` / `uuid` / `cbor` / `xxhash` / `elo` / `braille` / `utility` | Tokens, identifiers, codecs, hashing, ratings, terminal rendering, and AI decision-making: HMAC-SHA256 JWT sign/verify (`sign`/`verify` — fixed `HS256` header, `exp`/`nbf`/`iat` claims vs `now`, constant-time MAC compare), RFC 4122 UUID v4 (`uuid4`/`format`/`parse` — `SplitMix64`-driven, version/variant bits stamped; accepts hyphenated or bare hex, any case), deterministic CBOR (`Cbor`/`encode`/`decode`/`decode_prefix` — RFC 7049 canonical: shortest-form lengths, sorted map keys, definite lengths only — `json`'s binary sibling), xxHash32/64 (`xxh32`/`xxh64` — Collet r.5 spec vectors pinned, seed-parameterized), Elo + Glicko-1 (`expected`/`update`/`update_pair` zero-sum exchange; `Glicko` with `decayed`/`update` in i64 Q32 domain since variance denominators underflow Q16), Unicode braille canvas (`Braille` — 2×4-dot cells → `U+2800` blocks, `set`/`get`/`clear_pixel`/`render` for sub-cell terminal resolution), and Utility AI (`Consideration`/`Curve::{Linear,Quad,Inverse,Logistic,Step}` — Dave Mark response curves, compensated product scoring, `choose` argmax with lowest-index ties — deterministic `goap` alternative). |
| `msgpack` / `snowflake` / `sdf` / `ik` / `tournament` / `plot` / `brent` | Codec, ids, fields, kinematics, brackets, terminal charts, and root-finding: MessagePack codec (`Msg`/`encode`/`decode`/`decode_prefix` — smallest canonical int forms, `cbor`'s noncanonical sibling), Twitter snowflake ids (`Snowflake` — 41-bit ms + 10-bit worker + 12-bit seq, monotonic under clock rollback, seq-overflow bumps virtual ms), 2-D signed distance fields (`circle`/`rect`/`segment` + `union`/`intersect`/`subtract`/`smin` + `march` sphere-tracing — Íñigo Quilez formulas, geometry's continuous side), inverse kinematics (`two_bone` closed-form law-of-cosines in i64 raw space, `ccd` cyclic coordinate descent — CORDIC `atan2` driven, bit-exact replays), tournament brackets (`Bracket` single-elim with canonical recursive seeding + byes, `DoubleBracket` winners/losers/queue + grand final, `Swiss` score-group pairing with rematch avoidance), ASCII/Unicode plotting (`sparkline` 8-block levels, `Canvas` bottom-up `set`/`render`, `line` bucket-mean plots, `histogram` proportional bars), and Brent's method (`solve` — bisect/secant/IQI hybrid with Brent's acceptance tests, bracketed `roots` counterpart, best-effort bound on budget exhaustion). |
| `inflate` / `mt` / `fft` / `uri` / `snoise` / `qr` / `calendars` | Decompression, PRNG, transforms, identifiers, fields, codes, and dates: DEFLATE decompressor (`inflate`/`inflate_zlib`/`inflate_gzip` — stored/fixed/dynamic blocks, canonical Huffman, back-references), Mersenne Twister (`Mt19937` — Matsumoto–Nishimura init-by-array + twist, real-f64-free `next_fixed`), radix-2 Cooley–Tukey FFT (`fft`/`ifft`/`dft`/`magnitudes`/`peak_bin` — `Cx` fixed-point complex, non-pow2 falls back to exact DFT), RFC 3986 URI (`parse`/`resolve`/`pct_decode` — scheme/authority/path/query/fragment), Gustavson simplex noise (`simplex2`/`fbm2` — gradient noise's rotation-free sibling, lattice-zero), QR encoder byte-mode v1–10 (`encode` → `ModuleMatrix`/`to_terminal` — GF(2⁸) RS interleave, 8-mask penalty evaluation), and fixed-date calendars (`julian`/`hebrew`/`islamic`/`persian`/`easter` — Reingold–Dershowitz conversions off `civil`'s serial day). |
| `deflate` / `png` / `zip` / `murmur` / `ip` / `uuid7` / `base58` | Compression, images, archives, hashing, addresses, and ids: DEFLATE compressor (`deflate`/`deflate_stored`/`deflate_zlib`/`deflate_gzip`/`adler32` — greedy depth-1 LZ77 into fixed-Huffman blocks, `inflate`'s emit half), PNG codec (`decode`/`encode_gray`/`encode_rgb`/`encode_rgba` — 8-bit non-interlaced gray/palette/RGB/GA/RGBA, all five filters, CRC-verified chunks), ZIP archives (`list`/`extract`/`ZipWriter` — EOCD scan, stored+deflate methods, CRC-checked), MurmurHash3 (`murmur3_32`/`murmur3_128` — x86_32 and x64_128 variants, reference vectors pinned), IP addresses (`Ipv4`/`Ipv6`/`Cidr` — RFC 4291 `::` compression, embedded v4 tails, RFC 5952 canonical format, prefix containment), UUIDv7 (`uuid7`/`Uuid7` — RFC 9562 48-bit ms timestamp + monotonic virtual bump on clock stall — `uuid`'s sortable sibling), and Base58 (`encode`/`decode`/`encode_check`/`decode_check` + `BTC`/`FLICKR` alphabets — big-integer digit emission, double-SHA-256 checksum). |
| `tar` / `gif` / `midi` / `geo` / `bech32` / `punycode` / `ws` | Archives, images, scores, geodesy, checksummed strings, IDN, and framing: POSIX ustar (`list`/`extract`/`TarWriter` — checksum-verified headers, name/prefix split, deterministic writer), GIF89a decoder (`decode` — GIF-specific variable-width LZW with clear/EOI codes and dictionary growth, palette-index output matching `png`'s shape, non-interlaced scope), SMF parser (`parse`/`notes`/`tempo_map` — delta varints, running status, meta/SysEx, note on/off pairing), geodesy (`haversine`/`lambert`/`bearing`/`dest`/`midpoint`/`norm_lon` — spherical + Lambert–Andoyer flattening correction, km in `Fixed` since meters overflow Q16), Bech32/Bech32m (`encode`/`encode_m`/`decode`/`encode_segwit`/`decode_segwit`/`convert` — BCH `polymod` checksum, BIP-173/350 vectors, v0↔bech32 v1+↔bech32m consensus binding), Punycode (`encode`/`decode` — RFC 3492 bootstring, bias adaptation, DNS label cap), and WebSocket frames (`encode`/`decode`/`accept_key` — FIN/opcode, 16/64-bit lengths, masking, RSV+control-frame legality, SHA-1+base64 handshake). |
| `bmp` / `bencode` / `nbt` / `dns` / `checkcode` / `wkt` / `expr` | Images, wire formats, checksums, geometry text, and a calculator: BMP codec (`encode`/`decode` — uncompressed BI_RGB 24/32-bit, bottom-up or top-down, canonical 24-bit writer), Bencode (`decode`/`decode_prefix`/`encode` — BEP 3 ints/strings/lists/dicts, canonical sorted-key emit), Minecraft NBT (`parse`/`encode` — all 13 tags incl. lists/arrays, floats as raw bits, depth-limited), DNS wire (`build_query`/`parse` — compression pointers followed with loop guards, A/AAAA/CNAME/MX/SOA/TXT rdata), check digits (`luhn`/`isbn10`/`isbn13`/`ean13`/`upca`/`iban`/`vin`/`mrz_*` — Luhn, GS1, mod-97 with the country-length registry, ISO 3779, ICAO 9303), Well-Known Text (`parse`/`write` — POINT/LINESTRING/POLYGON/MULTI*/COLLECTION/EMPTY, 2-D `Fixed`, shortest-decimal emit), and a Pratt expression evaluator (`eval` — precedence-climbing TDOP, `i64` literals + vars + min/max/abs/clamp, checked arithmetic). |
| `toml` / `nmea` / `tle` / `obj` / `srt` / `sgf` / `otpauth` | Config, location, orbit, mesh, subtitle, game-record, and MFA formats: TOML (`parse`/`encode` — scalars/arrays/tables/array-of-tables/dotted keys, floats as `Fixed`, datetimes preserved as strings, canonical emit), NMEA 0183 (`parse`/`build`/`gga`/`rmc` — XOR checksum, `Fixed` lat/lon), Two-Line Elements (`tle::parse` — 69-column checksum, epoch/mean-motion fields, `period_seconds`), Wavefront OBJ (`obj::parse` — v/vt/vn/f with negative indices, `triangles`/`bbox`), SubRip subtitles (`srt::parse`/`emit`/`shifted` — `HH:MM:SS,mmm`, canonical CRLF), Smart Game Format (`sgf::parse`/`emit`/`moves`/`game_info`/`coord` — trees, variations, escapes), and otpauth URIs (`otpauth::parse`/`Otp::to_uri`/`Otp::code` — RFC 4648 base32 + HOTP/TOTP). |
| `wav` / `vtt` / `ass` / `pgn` / `stl` / `ini` / `udiff` | Audio, subtitle, game-record, mesh, config, and patch formats: RIFF/WAVE PCM (`parse`/`encode`/`samples_i16` — PCM/WAVEFORMATEXTENSIBLE tags, fmt+data chunks, chunk padding), WebVTT (`parse`/`emit`/`parse_time`/`emit_time` — `WEBVTT` magic, cue ids, `HH:MM:SS.mmm`, settings, NOTE/STYLE/REGION blocks), SSA/ASS (`parse`/`emit`/`ass_time`/`Event::start`/`end`/`text` — `Format:`-driven columns, `H:MM:SS.cc`, verbatim `Text`), PGN (`parse`/`emit`/`result` — `[Tag]` pairs, SAN movetext, `$n` NAGs, `{}` comments, `()` variations, terminators, black-to-move), STL (`parse`/`parse_ascii`/`parse_bin`/`emit`/`bbox` — ASCII solid/facet/vertex + binary 80-byte/u32 form, IEEE `f32` bits decoded to `Fixed` by hand), INI (`parse`/`emit`/`get`/`set` — `[section]`, `=`/`:` pairs, `;`/`#` comments, last-duplicate-wins, order preserved), and unified diffs (`parse`/`emit`/`apply` — `---`/`+++` headers, `@@ -a,b +c,d @@` hunks, ` `/`-`/`+`/`\` lines, exact-match apply). |
| `ics` / `vcf` / `pem` / `fen` / `gpx` / `m3u` / `tga` | Calendar, contact, crypto-envelope, board, GPS, playlist, and image formats: iCalendar (`parse`/`emit`/`parse_dt`/`emit_dt`/`get_prop`/`of_kind` — `VCALENDAR`/`VEVENT` components, `MARKER`-preserved nested, `YYYYMMDDTHHMMSS`), vCard 3.0 (`parse`/`emit`/`get`/`get_all` — folded lines, `NAME;params` resolution, `VERSION` required), PEM (`Pem`/`parse`/`encode` — `BEGIN`/`END` armor, base64 body, 64-col wrap, multi-block), FEN (`parse`/`emit`/`count` — 64-cell board, `w|b`, KQkq bits, en-passant, halfmove/fullmove), GPX (`parse`/`emit` — `wpt`/`rte`/`trkseg`/`trkpt`, `lat`/`lon` attrs → `Fixed`, `ele`/`time`/`name`, tag-scan XML), M3U (`parse`/`emit`/`total_duration` — `#EXTM3U`, `#EXTINF:secs,title`, verbatim directives), and TGA (`Tga`/`encode`/`decode` — 18-byte header, type 2/10, BGR(A), RLE packets, origin bits honored). |
| `der` / `rtf` / `exif` / `rss` / `id3` / `tzif` / `pcap` | Binary-tag, document, metadata, feed, timezone, and capture formats: ASN.1 DER (`parse`/`encode`/`Tlv::children`/`oid`/`integer`/`text`/`utc_time` — TLV walk, high-tag form, shortest-length rule, `civil`-bridged times), RTF (`text` — control words, `\'hh` bytes, `\uN`+`\uc` fallback skip, destination-group elision), EXIF (`parse_tiff`/`parse_jpeg`/`get`/`get_str`/`get_int`/`get_rational`/`entries` — II/MM orders, IFD0+EXIF+GPS sub-IFDs, value/offset resolution), RSS 2.0+Atom (`parse`/`emit` — unified `Item`s, entity/CDATA decode, `link href`), ID3 (`parse` — v2.3/4 synchsafe frames + v1 trailer, `title`/`artist`/`album`/`year`/`track`/`genre`/`frames`, Latin-1/UTF-8/UTF-16), TZif (`parse`/`offset_at`/`type_at` — v1 32-bit + v2/v3 64-bit blocks, transition table, POSIX-TZ footer), and pcap (`parse`/`packet` — us/ns magics, both endians, truncated-tail tolerance, `ts_ns` normalization). |
| `sha1` / `git` / `elf` / `http` / `mime` / `ssh` / `cpio` | Hash, VCS, executable, web, mail, key, and archive formats: SHA-1 (`Sha1`/`sha1`/`sha1_hex`/`hmac_sha1` — RFC 3174 streaming + RFC 2104 HMAC, the public home for git object names and TOTP backends), git (`store`/`parse_obj`/`object_name`/`open_loose`/`write_loose`/`parse_tree`/`emit_tree`/`parse_commit`/`pkt_line`/`pkt_flush`/`pkt_lines`/`ref_line` — `"type N\0body"` content, sha1 naming, zlib loose objects, pkt-line framing), ELF (`parse`/`section_name`/`section` — ELF32/64 × LE/BE, program + section headers, `shstrtab` resolution), HTTP/1.1 (`parse_request`/`parse_response`/`emit_request`/`emit_response`/`header`/`set_header`/`chunked` — request/status lines, Content-Length + chunked transfer), MIME (`parse`/`header`/`content_type`/`boundary`/`parts`/`decode_transfer`/`quoted_printable_decode`/`quoted_printable_encode` — folded headers, `multipart/*` splitting, base64/QP transfer encodings), OpenSSH keys (`string`/`fields`/`blob`/`parse_line`/`authorized_keys`/`fingerprint`/`emit_line` — wire strings/mpints, `authorized_keys` options skip, `SHA256:` fingerprints), and SVR4 newc cpio (`parse`/`find`/`emit` — `070701` hex headers, 4-byte alignment, `TRAILER!!!` terminator). |
| `macho` / `coff` / `wasm` / `x509` / `tls` / `ico` / `webp` | Executable, web, cert, TLS, and image-container formats: Mach-O (`parse`/`parse_fat`/`cmd_name`/`seg_name` — thin 32/64 × LE/BE + FAT multi-arch, load-command walk), COFF/PE (`parse`/`machine_name` — COFF header + optional PE32/PE32+ magic + 40-byte section table), WebAssembly (`parse`/`section` — `\0asm`+version 1, LEB128-sized section stream ids 0–12), X.509 (`parse` → `Cert{version,serial,issuer,subject,validity,sig_alg,signature}` — `der` TLV walk, RDN flattened to `/CN=…`, UTCTime/GeneralizedTime → Unix seconds), TLS records (`records`/`emit`/`handshake` — 5-byte header walk, CCS/alert/handshake/app-data types, 16384 cap, handshake `(type,body)` split), ICO/CUR (`parse`/`image` — 6-byte directory + 16-byte entries, PNG-or-DIB payload), and WebP (`parse`/`chunk` — RIFF `WEBP` chunks, `VP8X`/`VP8L`/`VP8 ` dimension decode — the RIFF wrapper over the pixel codecs). |
| `ttf` / `woff` / `sqlite` / `proto` / `bson` / `flac` / `ogg` | Font, database, serialization, and media-container formats: sfnt/TrueType (`parse`/`table`/`head`/`maxp`/`names` — offset table + directory, `head`/`maxp`/`name` typed views), WOFF (`parse`/`inflate_table` — `wOFF` header + 20-byte directory, deflate-compressed entries via `inflate`), SQLite3 (`parse`/`page1_tree`/`page1_cells` — the 100-byte header, page size/encoding/schema cookie, page-1 b-tree walk), Protocol Buffers wire (`tag`/`varint`/`len_field`/`fixed64_field`/`fixed32_field`/`fields`/`varint_at`/`bytes_at`/`string_at`/`fixed64_at`/`fixed32_at` — `(num<<3)|wire` tag stream, varint/fixed/LEN spans, groups rejected), BSON (`parse`/`emit`/`Val`/`get` — i32-length documents, all element types, IEEE payloads kept as raw bits), FLAC (`parse`/`streaminfo`/`comments` — `fLaC` + metadata chain, STREAMINFO packed fields, Vorbis comments), and Ogg (`pages`/`packets`/`emit_page`/`ogg_crc` — `OggS` walk, non-reflected CRC-32 verification, packet reassembly across pages). |
| `packfile` / `classfile` / `ar` / `plist` / `shp` / `pcapng` / `mbox` | VCS/VM/archive/config/geo/capture/mail containers: git packfile (`parse`/`parse_idx`/`find` — `PACK` v2/3 object headers, OFS/REF delta bases, zlib members via `inflate_zlib_count`, `.idx` v2 fanout lookup), Java `.class` (`parse`/`utf8`/`class_name` — `CAFEBABE` constant pool with 2-slot Long/Double, field/method/attribute tables), Unix ar archive (`parse`/`name`/`data`/`find` — `!<arch>` 60-byte headers, GNU `//` string-table names, BSD `#1/` inline names), Apple plist (`parse_bin`/`resolve`/`parse_xml`/`emit_xml`/`get` — `bplist00` object table + trailer, XML `<plist>` tree, raw IEEE bits for reals/dates), ESRI `.shp` (`parse`/`point`/`points`/`f64_fixed`/`f64_bits` — BE file header + LE records, doubles decoded to `Fixed` by hand), pcapng (`parse`/`packets` — endian-aware section blocks, IDB/EPB extraction), and mbox (`parse`/`headers`/`body` — `From ` line splits, `>From ` stays verbatim). |
| `dbf` / `iso9660` / `mvt` / `pgp` / `ply` / `fits` / `qcow2` | Attribute-table, filesystem, vector-tile, crypto-packet, mesh, astronomy, and VM-disk formats: dBASE III (`parse`/`cell`/`field_name`/`deleted` — 32-byte header + descriptor chain, flag-prefixed records), ISO 9660 (`parse`/`entries`/`find`/`both32`/`dir_rec` — sector-16 PVD, both-endian 733 fields, directory extent walk), Mapbox Vector Tile (`parse`/`geom`/`attrs`/`zigzag` — `proto`+`inflate_gzip` composition, MoveTo/LineTo/ClosePath command stream), OpenPGP (`packets`/`body`/`dearmor`/`crc24`/`tag_name` — RFC 4880 new/old length forms, partial-body chunking, ASCII armor), PLY (`parse`/`cell`/`tokens` — ascii + both-endian binary rows, list properties, raw IEEE bits), FITS (`parse`/`get`/`get_int` — 80-byte cards in 2880 blocks, `BITPIX × NAXISn` data math, multi-HDU), and QCOW2/3 (`parse`/`cluster_size`/`l1_needed`/`incompat` — `QFI\xFB` BE header, backing path, refcount/L1/snapshot offsets). |
| `cab` / `fat` / `jpeg` / `icns` / `ttc` / `bdf` / `pdf` | Archive, filesystem, image, icon, font, bitmap-font, and document formats: MS-CAB (`parse`/`folder_idx`/`folder_bytes`/`extract` — MSCF header, reserved areas, Stored/MSZIP `CK`+DEFLATE folders), FAT (`parse`/`fat_entry`/`eoc`/`chain`/`read_chain`/`dir_slot`/`entries`/`entry_name`/`file_bytes`/`find` — BPB geometry, FAT12/16/32, packed FAT12 entries), JPEG (`parse`/`app`/`is_sof`/`standalone` — marker-segment walk, entropy scan with FF00-stuffing and RSTn handling, APPn prefix select), ICNS (`parse`/`image`/`is_png`/`is_jp2`/`kind`/`entry_name` — `icns` container entries, PNG/JP2/RGB/mask tags), TTC (`parse`/`fonts`/`font`/`is_collection` — `ttcf` collection header, offset table, v1/v2 DSIG), BDF (`parse`/`glyph`/`row`/`row_at`/`bit`/`render` — STARTFONT/CHARS blocks, BBX metrics, MSB-first hex bitmaps), and PDF (`parse`/`obj_at`/`obj`/`dict_get`/`root`/`pages`/`page_count`/`page_ids` — `%PDF` header, `startxref`+classic xref table, trailer/Root/Pages walk, exact-decimal reals — xref streams out of scope). |
| `ebml` / `isobmff` / `aiff` / `xpm` / `gltf` / `wad` / `svg` | Media, model, and game-asset containers: EBML (`parse`/`children`/`uint`/`int`/`text`/`utf8`/`float_bits`/`date`/`vint`/`find`/`find_all`/`is_master`/`data` — RFC 9559 VINT ids/sizes, unknown-size masters, Matroska/WebM element walk), ISO BMFF (`parse`/`children`/`find`/`find_path`/`major_brand`/`compatible_brands`/`mvhd`/`tkhd`/`stts`/`stsz`/`chunk_offsets` — box tree, largesize+uuid headers, `meta` flags skip), AIFF/AIFC (`parse`/`comm`/`ssnd`/`chunk`/`extended80` — FORM chunks, 80-bit extended rate → `Fixed`), XPM (`parse`/`pixel`/`symbol`/`transparent`/`quoted_lines` — XPM3 quoted lines, multi-char symbols, `c` key color rows), glTF GLB (`parse`/`chunk_data`/`json_bytes`/`json_len`/`bin`/`json` — `glTF` v2 header, JSON chunk delegated to `json`), Doom WAD (`parse`/`is_iwad`/`lump`/`find`/`find_name`/`find_all`/`block` — IWAD/PWAD directory, uppercase 8-byte names, marker blocks), and SVG path data (`parse`/`bbox`/`Seg`/`P2` — M/L/H/V/C/S/Q/T/A/Z abs+rel, reflection-resolved S/T, exact-decimal `Fixed` coords). |
| `vox` / `dds` / `modfile` / `chip8` / `ines` / `tap` / `ips` | Retro game assets, consoles, and dev-tool formats: MagicaVoxel `.vox` (`parse`/`palette`/`rgba`/`color`/`DEFAULT_PALETTE` — `VOX` magic, MAIN chunk walk, SIZE/XYZI/RGBA, the 0xAABBGGRR default palette), DirectDraw Surface headers (`parse`/`block`/`data`/`is_compressed`/`is_cubemap`/`is_volume`/`top_mip_size`/`PixelFormat`/`Dx10Header` — 124-byte header, FourCC vs RGB layouts), ProTracker `.mod` (`parse`/`pattern`/`row`/`sample_data`/`amiga_hz_x100`/`PERIODS` — 15/31-sample layouts, period table, 4-byte event cells), a CHIP-8 interpreter (`Chip8`/`step`/`press`/`run_frame`/`pixels`/`COSMAC`/`MODERN` — 4K memory, timers, XOR sprites, both quirk sets), iNES/NES 2.0 ROM headers (`parse`/`prg_at`/`chr_at`/`end`/`fits`/`Nes`/`Mirroring`/`Tv` — exponent-multiplier sizes, PAL, battery, trainers), Test Anything Protocol v14 (`parse`/`summary`/`ok`/`plan`/`bail_out`/`skipped_all`/`version` — plan, points, TODO/SKIP directives, YAML blocks), and IPS patches (`parse`/`emit`/`apply`/`diff` — u24 offsets, RLE records, Lunar IPS truncation extension, minimal patch generation). |
| `nsf` / `gbs` / `psid` / `spc` / `vgm` / `psf` / `figlet` | Retro game music and font formats: NSF NES music (`parse`/`region`/`has_chip`/`is_banked`/`end`/`fits`/`Nsf`/`Region`/`Chip` — 128-byte header, load/init/play addrs, expansion audio bitmask, bankswitch init), GBS Game Boy music (`parse`/`uses_timer`/`timer_hz`/`data_at`/`Gbs` — 112-byte header, TMA/TAC timer playback), PSID/RSID SID music (`parse`/`kind`/`uses_cia`/`sid_model`/`file_load`/`Psid`/`Kind`/`SidModel` — big-endian v1/v2 headers, embedded load addresses, multi-SID flag decoding), SPC SNES snapshots (`parse`/`ram`/`dsp`/`ipl`/`Spc`/`Tag`/`TagKind` — PC/A/X/Y/PSW/SP register restore, ID666 text vs binary tags), VGM video game music logs (`parse`/`commands`/`gd3`/`Vgm`/`Cmd`/`RATE` — EOF/loop/data offsets, wait+write command stream walk, UTF-16 GD3 tags), PSF1/PSF2 console fonts (`parse`/`version`/`glyph`/`unicode`/`Psf`/`Version` — 512-glyph mode, UTF-16LE mapping table walk), and FIGlet `.flf` fonts (`parse`/`glyph`/`render`/`Figlet`/`STANDARD` — `flf2a` header, 95 standard glyphs, hardblank/endmark stripping, horizontal smushing render). |
| `gb` / `gba` / `z64` / `sfc` / `fds` / `tzx` / `d64` | Retro machine ROM and media images: Game Boy cartridges (`parse`/`Gb`/`Cgb`/`Cart`/`Dest`/`NINTENDO_LOGO`/`HEADER` — 0x100 entry, 48-byte logo check, title/CGB/SGB flags, cartridge type, ROM/RAM size codes, header+global checksums), Game Boy Advance (`parse`/`checksum`/`Gba`/`NINTENDO_LOGO` — 156-byte compressed logo, game/maker codes, fixed 0x96 byte, complement checksum), Nintendo 64 ROMs in all three endian layouts (`parse`/`byte_at`/`magic_of`/`unswap_v64`/`Z64`/`ByteOrder` — z64/v64/n64 magic sniffing, PC/clock/CRC/name/serial decode), Super Famicom/SNES images (`parse`/`Sfc`/`MapMode`/`COPIER` — 512-byte copier-header detection, LoROM/HiROM/ExHiROM header scoring by checksum^complement, map mode, title), Famicom Disk System disks (`parse`/`side`/`Fds`/`SIDE` — `FDS\x1A` fwNES header or raw 65500-byte sides), ZX Spectrum TZX tapes (`parse`/`blocks`/`Tzx`/`Block`/`ID` — `ZXTape!` signature, per-block-id length table, iterator over the block stream), and Commodore 1541 D64 disk images (`parse`/`sector_at`/`disk_name`/`free_sectors`/`dir`/`petscii`/`D64`/`Entry`/`Kind` — per-track sector geometry, BAM free counts, PETSCII names, directory chain walk). |
| `lha` / `atr` / `cue` / `d88` / `xm` / `it` / `s3m` | Archive, disk-image, and tracker formats: LHA/LZH members (`parse`/`entries`/`Member`/`Method` — level 0/1/2 headers, byte-sum checksum, extension-block filename override, packed-data walk), Atari ATR disks (`parse`/`sector`/`Atr` — 0x0296 magic, 16-byte paragraph sizing, 128-byte boot-sector quirk for double density), CUE sheets (`parse`/`mmssff`/`Cue`/`Track` — FILE/TRACK/INDEX/PREGAP commands, 75-fps frame math, per-track metadata), NEC D88 disks (`parse`/`sectors`/`D88`/`Sector`/`Sectors` — 688-byte header, 164-entry track table, C/H/R/N sector headers with density/deleted/status), FastTracker XM (`parse`/`pattern`/`pattern_cells`/`instrument`/`sample`/`Xm`/`Pattern`/`Cell` — `Extended Module:` header, order table, packed-cell bitmask decode, instrument/sample header walk), Impulse Tracker IT (`parse`/`pan`/`volume`/`message`/`It` — `IMPM` header, channel pan/vol tables, parapointer offset tables, message slice), and Scream Tracker 3 S3M (`parse`/`orders`/`sequence`/`channel`/`channel_on`/`instrument_ptr`/`pattern_ptr`/`S3m` — `SCRM` magic, channel enable table, `0xFE`/`0xFF` order bytes, u16-paragraph pointers). |
| `arj` / `pak` / `pcx` / `xbm` / `pnm` / `ras` / `farbfeld` | Legacy archive and image formats: ARJ archives (`parse`/`entries`/`Member`/`Method`/`header` — `60 EA` magic, 30-byte fixed header with DOS timestamp/packed/original/crc16, extension-block chain, packed-data walk), Quake PACK (`parse`/`entry`/`entries`/`find`/`Entry`/`Pak`/`ENTRY_SIZE` — 64-byte directory entries, 56-byte NUL-padded names, case-insensitive find), ZSoft PCX (`parse`/`decode`/`Pcx`/`HEADER` — 128-byte header, palette plane/bytes-per-line fields, `0xC0`-tagged RLE literal-escape decode), X11 XBM (`parse`/`pixel`/`stride`/`Xbm` — C-source `#define *_width`/`*_height` + `{ 0x.. }` bits, LSB-first packing), Netpbm (`parse`/`pixels`/`pixel_bytes`/`raster_len`/`Pnm`/`Kind` — `P1`..`P6` magic, `#` comments, 16-bit maxval width, PBM bit packing), Sun Raster (`parse`/`data`/`colormap`/`Ras`/`Kind`/`MAGIC` — big-endian 32-byte header, encoding ids 0-4, colormap slicing), and farbfeld (`parse`/`pixel`/`pixels`/`raster_len`/`Farbfeld`/`HEADER`/`PIXEL` — 16-byte `farbfeld` header, big-endian u16 RGBA pixels). |
| `vhd` / `vmdk` / `vdi` / `dmg` / `chd` / `npy` / `mat` | Virtual-disk and scientific-data containers: Microsoft VHD footer (`parse`/`checksum_ok`/`Vhd`/`Kind`/`FOOTER` — `conectix` cookie, big-endian fields, one's-complement checksum, CHS geometry, GUID), VMware VMDK descriptors (`parse`/`Vmdk`/`Extent`/`Access`/`Kind`/`SPARSE_MAGIC` — `key=value` pairs, `ddb.*` properties, `RW`/`RDONLY`/`NOACCESS` extent lines with quoted filenames and byte offsets), VirtualBox VDI (`parse`/`Vdi`/`Kind`/`SIGNATURE` — `<<< Oracle VM VirtualBox Disk Image >>>` banner, `0xBEDA107F` signature, block/data offsets, four UUIDs), Apple UDIF/DMG (`parse`/`bytes`/`Dmg`/`Kind`/`TRAILER` — `koly` trailer, data-fork offsets, segment UUID, image-variant ids), MAME CHD (`parse`/`Chd`/`MAGIC` — `MComprHD` magic, version 1–5 dispatch: v3/v4 hunk+CHS headers vs v5 compressor list and map/meta offsets), NumPy `.npy` (`parse`/`item_size`/`elems`/`data`/`Npy`/`MAGIC` — v1 u16 vs v2/v3 u32 header lengths, `descr`/`fortran_order`/`shape` dict fields), and MATLAB Level-4 `.mat` (`parse`/`Var`/`Prec`/`Class`/`Mat` — 20-byte MOPT preamble, endianness/precision/class digits, `real`/`imag_part`/`end_at` block walk). |
| `ethernet` / `ipv4` / `ipv6` / `udp` / `tcp` / `icmp` / `arp` | Wire-format network headers: Ethernet II frames (`parse`/`Vlan`/`Ethernet`/`HEADER` + `TYPE_*`/`VLAN_TPIDS` — stacked 802-1Q/QinQ tags, 802-3 length-vs-EtherType split), IPv4 (`parse`/`checksum_ok`/`Ipv4` — IHL options, flags+fragment field, RFC 1071 one's-complement verification), IPv6 (`parse`/`is_extension`/`Ipv6`/`EXTENSION_HEADERS` — traffic class, 20-bit flow label, next-header chaining), UDP (`parse`/`payload`/`data_len`/`Udp` — length-validated datagram slicing), TCP (`parse`/`has`/`Tcp`/`FLAG_*` — 9-bit flags incl. NS, data-offset options walk), ICMPv4 (`parse`/`identifier`/`sequence`/`gateway`/`Icmp`/`Kind` — echo id/seq vs redirect gateway views of the rest field), and ARP (`parse`/`op`/`sender_ipv4`/`target_ipv4`/`sender_mac`/`target_mac`/`Arp`/`Op` — generic hlen/plen address slicing). |
| `ne` / `le` / `aout` / `dex` / `optionrom` / `cbfs` / `ifd` | Executable, firmware and boot formats: Windows 16-bit New Executable (`parse`/`is_dll`/`dgroup_model`/`Ne`/`HEADER`/`FLAG_DLL` — MZ stub to `e_lfanew`, entry/resource/module-ref/name tables, CS:IP + SS:SP), OS/2 Linear Executables (`parse`/`Le`/`Kind`/`HEADER` — `LE` vs `LX` signatures, CPU/OS types, EIP/ESP object pointers, object/resource/import/fixup table offsets), Unix a.out (`parse`/`syms_at`/`Aout`/`Kind`/`HEADER` + `OMAGIC`/`NMAGIC`/`ZMAGIC`/`QMAGIC` — NetBSD `mid` packing), Android DEX (`parse`/`version`/`little_endian`/`Dex`/`HEADER`/`ENDIAN_TAG` — `dex\n` magic, Adler-32 + SHA-1, all seven index tables as count/offset pairs), PCI option ROMs (`parse`/`pcir`/`OptionRom`/`Pcir`/`MAGIC` — `0x55AA`, 512-byte units, `PCIR` vendor/device/class/code-type/last-image), coreboot CBFS (`parse`/`Cbfs`/`CbfsEntry`/`Kind`/`MAGIC`/`ALIGN` — `LARCHIVE` magic, BE length/type/checksum/offset, NUL names, 64-byte-aligned walk), and Intel Flash Descriptor (`parse`/`Region`/`Ifd`/`SIGNATURE` + `REGION_*` — `0x0FF0A55A`, FLMAP0/1 base-address unpacking, 16 FLREG base/limit entries). |
| `dicom` / `nifti` / `nrrd` / `nc` / `grib` / `pdb` / `mol2` | Scientific, medical, meteo and molecular data: DICOM P10 (`parse`/`Element`/`Dicom`/`MAGIC_AT`/`LONG_LEN` — 128B preamble + `DICM`, explicit-VR tag walk with u32-length VRs, `get`/`text` tag lookup), NIfTI-1 (`parse`/`Nifti`/`Kind`/`HEADER` — 348B header, LE/BE `sizeof_hdr` detection, `dim`/`datatype`/`bitpix`, float fields as raw u32 bits, `n+1`/`ni1` kinds), NRRD (`parse`/`Nrrd`/`Field` — `NRRD000x` versions, ordered `key: value` fields, `get`/`sizes`/`data_at`), NetCDF classic (`parse`/`Nc`/`Dim`/`Att` — `CDF` + version 1/2/5, `numrecs`, dim/global-attribute lists, NC type tags), GRIB (`parse`/`Grib`/`Section`/`Kind` — ed1 3-byte length + indicator-section centre/table, ed2 u64 length + numbered-section walk), PDB (`parse`/`Pdb`/`Atom`/`Cell` — fixed-column ATOM/HETATM serial/name/residue/chain/resseq/xyz as integer milliunits, CRYST1 cell + space group), and Tripos MOL2 (`parse`/`Mol2`/`AtomRow` — `@<TRIPOS>` sections, molecule counts/mol_type/charge_type, atom rows as fixed-point). |
| `deb` / `ole` / `rar` / `rpm` / `x7z` / `xar` / `xz` | Package, archive and compound-document envelopes: Debian `.deb` (`parse`/`Deb`/`Compression` — thin layer over `ar`: first member `debian-binary`, control/data tarballs classified by suffix), OLE2 CFB (`parse`/`Ole`/`DirEntry` + `ENTRY_*`/`FREESECT`/`ENDOFCHAIN` — `D0CF11E0` magic, sector geometry, 109-slot DIFAT → FAT → 128B directory chain with UTF-16 names), RAR (`parse`/`Rar`/`Block`/`Kind` — RAR4 `Rar!\x1A\x07\x00` signature + HEAD_TYPE/FLAGS/SIZE + ADD_SIZE chain walk, RAR5 signature classified), RPM (`parse`/`Rpm`/`Header` — 96B lead `EDABEEDB`, `8EA8E8` header structures with BE index/store counts, signature then 8-aligned main header), 7z (`parse`/`SevenZ`/`MAGIC`/`K_END` — signature header, next-header offset/size/CRC resolved via `next_header()`), XAR (`parse`/`Xar`/`Checksum` — `xar!` magic, u16 header size, compressed/uncompressed TOC lengths, checksum id), and XZ (`parse`/`Xz`/`Block`/`Check`/`check_len` — `FD377A585A00` magic, stream flags reserved-bit + check-id nibbles, first block `(n+1)*4` header). |
| `ext2` / `ntfs` / `hfsplus` / `ufs` / `minix` / `xfs` / `exfat` | Filesystem superblock and boot-sector formats: ext2/ext3/ext4 (`parse`/`Ext2` + `MAGIC`/`STATE_*`/`INCOMPAT_*` — superblock at 1024, `1024<<log_block_size` geometry, group/inode counts, feature masks + UUID/label), NTFS boot sector (`parse`/`Ntfs` — `NTFS    ` OEM, bytes/sector x sectors/cluster, `$MFT`/`$MFTMirr` LCNs, negative-signed cluster factors expanded to bytes), HFS+/HFSX (`parse`/`HfsPlus`/`Signature`/`Fork` — `H+`/`HX` at 1024, BE counts and block geometry, five `ForkData` descriptors), UFS1/2 (`parse`/`parse_at`/`Ufs`/`MAGIC_UFS*` — `fs_magic` at +1372 picks the layout, group geometry, cstotal free counts, `fs_fsmnt`), MINIX v1/v2 (`parse`/`Minix`/`Magic` — 0x137F/138F/2468/2478 select 14/30-char names and 16/32-bit zone count), XFS (`parse`/`Xfs`/`MAGIC` — `XFSB` BE superblock, AG layout, inode sizing, icount/ifree/fdblocks, UUID + name), and exFAT (`parse`/`ExFat`/`OEM` — `EXFAT   ` + hard `MustBeZero` check, shift-encoded geometry, root-cluster byte offset, flags/serial). |
| `bsp` / `mdl` / `md2` / `mpq` / `grp` / `vtf` / `vpk` | Game-engine asset containers: Quake BSP (`parse`/`Bsp`/`Lump`/`Kind`/`Q1_LUMPS`/`Q2_LUMPS` — bare version 29 vs `IBSP` + 38/46, 15/19 `(offset,len)` lump directories bounds-checked, family-aware `lump_name`), Quake MDL (`parse`/`Mdl` — `IDPO` v6, scale/translate/eye as raw u32 bits, skin/tris/frames counts), Quake II MD2 (`parse`/`Md2`/`section_at`/`section_name` — `IDP2` v8, six-offset section table bounds-checked), Blizzard MPQ (`parse`/`Mpq` — `MPQ\x1A`, `512<<shift` sectors, hash/block table ranges, v2 hi-table 64-bit + 16-bit high halves), Build GRP (`parse`/`Grp`/`Entry`/`file`/`find` — `KenSilverman` signature, 12.3 names, contiguous blobs), Valve VTF (`parse`/`Vtf` — `VTF\0` + 7.x version pair, reflectivity/bump raw bits, image format + mipmaps + thumbnail), and VPK (`parse`/`Vpk` — `0x55AA1234` v1/v2, tree size, v2 file-data/archive-md5/signature section offsets). |
| `sjis` / `eucjp` / `iso2022` / `big5` / `gbk` / `euckr` / `utf16` | Legacy CJK encodings and UTF-16: Shift_JIS (`next`/`count`/`to_kuten`/`Next` — WHATWG lead `0x81-0x9F`/`0xE0-0xFC` + trail `0x40-0x7E`/`0x80-0xFC`, halfwidth katakana, ku/ten projection), EUC-JP (`next`/`count`/`Next` — `0x8E` katakana, `0x8F`+2 = JIS X 0212, `0xA1-0xFE`×2 = JIS X 0208), ISO-2022-JP (`Decoder`/`escape`/`count`/`Set`/`Out` — RFC 1468 escape designations `ESC ( B`/`( J`/`$ B`/`$ @`/`$ ( D`, stateful G0 switching), Big5 (`next`/`point`/`count` — lead `0x81-0xFE` × trail `0x40-0x7E`/`0xA1-0xFE`, linear point index), GBK (`next`/`point`/`count`/`is_gbx_trail` — `0x81-0xFE` × `0x40-0xFE` sans `0x7F`, GBK-only low trails), EUC-KR (`next`/`count` — KS X 1001 `0xA1-0xFE`×2), and UTF-16 (`endianness`/`unit`/`next`/`encode`/`count`/`Endianness`/`Next` — BOM detect, surrogate-pair combine, lone-surrogate `Unpaired`, `0xFFFD` substitution). |
| `iff` / `avi` / `flv` / `caf` / `voc` / `las` / `woff2` | Chunked multimedia and point-cloud containers: EA IFF-85 (`parse`/`Iff`/`Chunk`/`chunk_at`/`chunks`/`subform`/`FORM`/`LIST`/`CAT` — BE32-sized chunk walk with pad-to-even, nested FORM/LIST), RIFF AVI (`parse`/`Avi`/`Stream`/`is_interleaved`/`stream_name` — LE32 chunks, `hdrl`/`avih` + `strl`/`strh` streams, `movi` list), FLV video (`parse`/`Flv`/`Tag`/`TagKind`/`tag_at`/`tags`/`has_audio`/`has_video` — `FLV` header + BE24 tag sizes/timestamps, PrevTagSize chain), Core Audio CAF (`parse`/`Caf`/`Desc`/`chunk_at`/`chunks`/`desc`/`audio_at` — `caff` header, BE64-sized chunks, −1 = runs-to-EOF, 32B `desc` ASBD), Creative VOC (`parse`/`Voc`/`Block`/`BlockKind`/`block_at`/`blocks`/`check_ok` — `Creative Voice File` banner, `!version+0x1234` check, LE24-sized block stream), ASPRS LAS lidar (`parse`/`Las`/`points`/`point_at`/`system_id`/`software` — `LASF`, version-gated 227/235/375-byte headers, f64 scale/offset as raw u64 bits, 64-bit counts for v1.4), and WOFF2 (`parse`/`Woff2`/`is_valid_flavor`/`is_collection` — 48-byte `wOF2` header, flavor/table-size fields, meta/priv offset+len pairs). |
| `parquet` / `avro` / `arrow` / `tiff` / `tds` / `dxf` / `eps` | Columnar-data files, tag directories, and CAD/DSC interchange: Apache Parquet envelope (`parse`/`Parquet`/`PAR1`/`PARE` — leading `PAR1`, trailing `PAR1`/`PARE` for encrypted footers, u32 LE footer-metadata length at len−8), Apache Avro OCF (`parse`/`Avro`/`Meta`/`Block`/`meta`/`blocks`/`zigzag` — `Obj\x01` magic, zigzag-varint metadata map with negative-count block form, 16-byte sync marker verified per data block), Apache Arrow IPC file (`parse`/`Arrow`/`Message`/`message_head`/`messages`/`MAGIC`/`CONTINUATION` — `ARROW1\0\0` magic both ends, i32 footer length, 0xFFFFFFFF-continuation vs legacy message envelopes), TIFF 6.0 + BigTIFF (`parse`/`Tiff`/`Entry`/`Type`/`entries`/`next_ifd`/`byte_len`/`data_at` — `II`/`MM` byte order, magic 42/43, 12-byte classic vs 20-byte BigTIFF IFD entries, inline-value iff `count*size ≤ 4/8`, BE inline SHORT in the high half), 3DS binary (`parse`/`Tds`/`Chunk`/`kind_name`/`chunk_at`/`chunks`/`object_name`/`find`/`vertices`/`faces` — `{id:u16, len:u32 incl. header}` chunk tree, `MAIN`→`EDITOR`→`OBJECT` (NUL name first) →`MESH`→`VERTICES`/`FACES`), AutoCAD DXF ASCII (`pairs`/`sections`/`entities`/`is_complete`/`Pair`/`Section`/`Entity` — alternating integer group code + raw value lines, `0`/`SECTION`…`0`/`ENDSEC` spans, `0`/`EOF` terminator), and EPS/DSC (`parse`/`Eps`/`Comment`/`comments`/`key`/`val` — `%!PS-Adobe-x.y` + optional ` EPSF-`, `%%BoundingBox`/`%%Pages`/`%%Page`/`%%Trailer`/`%%EOF` comment walk). |
| `thrift` / `flatbuf` / `capnp` / `ion` / `regf` / `evtx` / `prefetch` | Schema-driven serialization frames and Windows forensics artifacts: Thrift TBinaryProtocol (`parse`/`Thrift`/`Kind`/`kind_of`/`frame`/`name` — strict `0x80010000|type` versioned header vs unversioned name-length form, method name + seqid, TFramedTransport u32-BE frame size), FlatBuffers (`parse`/`Flatbuf`/`Vtable`/`vtable`/`field`/`field_count`/`u32_field` — u32 root offset + optional 4-byte `file_identifier`, i32 signed back-offset to the vtable, zero voffset = absent field), Cap'n Proto stream framing (`parse`/`Capnp`/`segment_count`/`segment` — `u32 count−1` + u32 word-size table padded to an even count, 8-byte segment words), Amazon Ion binary (`parse`/`Ion`/`Value`/`varuint`/`value_at`/`values`/`kind_name`/`MAGIC` — `E0 01 00 EA` BVM, type-nibble × length-nibble TLV, `lo=14` varuint length, `lo=15` null/terminator), Windows registry hive (`parse`/`Regf`/`Hbin`/`Cell`/`hbins`/`cells`/`root_cell_abs` — `regf` header, dual sequence-number check, root cell rel. `0x1000+32`, 4096-aligned `hbin` blocks, signed i32 cell sizes with negative=allocated), Windows Event Log (`parse`/`Evtx`/`chunks`/`crc32`/`header_crc`/`crc_ok`/`CHUNK_SIZE` — `ElfFile\0` header, 128-byte header + header-block-size checks, `ElfChnk\0` chunks at 64 KiB boundaries, table-free CRC32 over header[0..120]), and Windows Prefetch (`parse`/`Prefetch`/`Version`/`version_of`/`name`/`hash`/`run_count` — `SCCA` + versions 17/23/26/30/31, `MAM\x04` compression marker, UTF-16LE name, version-dependent hash/run-count offsets). |
| `gds` / `edif` / `lef` / `def` / `liberty` / `udf` / `vhdx` | EDA / semiconductor-design data plus disc & virtual-disk metadata: GDSII stream (`parse`/`Gds`/`Record`/`records`/`i16s`/`i32s`/`strval`/`tag_name`/`dtype_name` — `{reclen:u16 BE incl. header, tag, dtype}` record walk, `HEADER` i16 version, IBM-excess-64 reals kept as raw bytes), EDIF netlist (`tokens`/`Token`/`version`/`cells`/`libraries`/`name` — LISP forms, `;` comments, `edifVersion` triple, `(cell`/`(library` counts), LEF physical abstracts (`parse`/`Lef`/`macros`/`pins` — `VERSION`, `UNITS DATABASE MICRONS`, `MACRO`/`PIN`…`END` blocks), DEF design files (`parse`/`Def`/`components`/`nets` — `VERSION`/`DESIGN`, `- inst macro` rows inside `COMPONENTS n ; … END`), Liberty timing (`parse`/`Lib`/`groups`/`values` — `library (name)`, `cell (…)` group args, `key : value ;` attributes), UDF volume recognition (`parse`/`Udf`/`descriptors`/`has_avdp`/`SECTOR`/`IDS` — sector-16+ `BEA01`/`NSR02`/`NSR03`/`TEA01` VRS, AVDP tag 2 at sector 256), and VHDX (`parse`/`Vhdx`/`Header`/`header`/`active`/`HEADER_BASE` — `vhdxfile` signature + 512B UTF-16 creator, dual `head` log headers at 64 KiB stride, highest sequence wins). |
| `blend` / `fbx` / `glb` / `abc` / `pmd` / `pmx` / `bvh` | 3D/CG production formats: Blender `.blend` (`parse`/`Blend`/`Block`/`blocks`/`dna_at`/`BLOCKS_AT` — `BLENDER` + pointer-size/endianness flags + version digits, `{code, size, old_mem_addr:ptr, sdna, count}` block chain in the header's own endianness, `ENDB` terminator, `DNA1` locator), Kaydara FBX binary (`parse`/`Fbx`/`Node`/`nodes`/`MAGIC`/`WIDE_VERSION` — `Kaydara FBX Binary  \0\x1A\0` + u32 version, 32-bit node records below 7500 vs 64-bit above, `end_offset==0` null record), glTF binary container (`parse`/`Glb`/`Chunk`/`chunks`/`json`/`bin`/`JSON`/`BIN` — `glTF` + version + total length, `{u32 len, u32 type}` chunk chain, declared length must fit the data), Alembic Ogawa stream (`parse`/`Abc`/`Group`/`group`/`MAGIC` — `\x89Ogawa\x0D\x0A` magic + `frozen` + version, u64 child-count groups with `u64::MAX` leaf marker carrying `(size, offset)`), MikuMikuDance PMD (`parse`/`Pmd`/`VERSION_1_0`/`NAME_LEN`/`COMMENT_LEN` — `Pmd` + raw version bits, 20B Shift-JIS name + 256B comment, vertex count), PMX (`parse`/`Pmx`/`VERSION_2_0`/`VERSION_2_1`/`HEADER_SIZE`/`utf8`/`index_size` — `PMX ` + version + 8B settings header, encoding flag and per-kind index widths 1/2/4), and BVH motion capture (`parse`/`Bvh`/`joints`/`frames`/`frame_time_ms` — `HIERARCHY` `ROOT`/`JOINT`/`CHANNELS`, `MOTION` `Frames:`/`Frame Time:` parsed to integer milliunits). |
| `gzip` / `bzip2` / `zstd` / `lz4f` / `snappy` / `brotli` / `zlib` | Compression container formats: gzip member wrapper (`parse`/`Gzip`/`data_at`/`trailer_at`/`isize`, `FTEXT`..`FCOMMENT` — `1F 8B` + CM/FLG/MTIME/XFL/OS, flag-gated NUL-terminated fields, `{crc32, isize}` trailer), bzip2 stream (`parse`/`Bz2`/`block_at`/`end_at`/`block`/`BLOCK_MAGIC`/`EOS_MAGIC` — `BZh`+digit, `0x314159265359` block magic + crc/randomised/u24 origPtr, `0x177245385090` terminator), Zstandard frame (`parse`/`Zstd`/`header_bytes`, `MAGIC`/`SKIPPABLE_MIN`/`SKIPPABLE_MAX` — header-descriptor fcs/single-segment/checksum/dict-id width flags + optional window/content-size, `0x184D2A5x` skippables), LZ4 frame (`parse`/`Lz4f`/`blocks`/`Block` — FLG version/BD block-max, bit31 uncompressed marker, `0` end mark; pairs with `crate::lz4`), Snappy framed (`parse`/`chunks`/`Chunk`/`mask`/`unmask`, `IDENT`/`COMPRESSED`/`UNCOMPRESSED`/`PADDING`/`SKIPPABLE_*` — `0xFF`+`sNaPpY` identifier, `{u8 type, u24 len}` chunks with masked CRC32C), brotli stream head (`window_bits`/`Bits` — magic-less WBITS LSB-first ladder), and zlib prelude (`parse`/`Zlib`/`window_size`/`dict_id`/`adler_at`/`adler` — CMF/FLG with `%31` FCHECK, FDICT dictionary id, trailing Adler32). |
| `ups` / `bps` / `aps` / `ppf` / `gdiff` / `rdiff` / `bsdiff` | Patch & delta formats (companions to `ips`/`vcdiff`): UPS (`parse`/`Ups`/`records`/`Record`/`crcs`/`varint`, `MAGIC`/`TRAILER` — `UPS1` + byuu varints (MSB-terminal + shift bias) + XOR records + 3 trailing CRCs), BPS (`parse`/`Bps`/`actions`/`Action`/`svarint` — `BPS1` + metadata-length varint + `v&3`/`v>>2+1` action stream with signed-varint copy offsets), APS/N64 (`parse`/`Aps`/`records`/`Patch`, `MAGIC`/`DESC_LEN`/`RECORDS_AT` — `APS10` + 50B description + `{u32BE offset, u8 len, data}` with `len==0` RLE form), PPF (`parse`/`Ppf`/`records`/`Record`/`Encoding` — `PPF10/20/30`, v3 bin/Gi encoding selects u32/u64 offsets), GDIFF (`parse`/`commands`/`Command`, `MAGIC`/`OP_EOF`/`OP_CHECKSUM` — `D1 FF D1 FF` + version + 1-246 immediate literals and 249-253 offset/len-width copy matrix), librsync rdiff (`parse`/`Rdiff`/`Kind`/`commands`/`Command` — `rs\x02 6` delta magic, signature magics, `0x01..0x40` immediate literals, `0x41-0x44`/`0x45-0x54` operand-width matrix), and BSDIFF (`parse`/`Bsdiff`/`ctrl_at`/`diff_at`/`extra_at` — `BSDIFF40` + 3 u64LE sizes locating the bzipped ctrl/diff/extra sections). |
| `fasta` / `fastq` / `gff` / `bed` / `genbank` / `stockholm` / `newick` | Bioinformatics formats: FASTA (`records`/`Record`/`is_fasta` — `>` defline + IUPAC letters with whitespace/digits stripped), FASTQ (`records`/`Record`/`phred33`/`phred64` — wrapped sequence + quality collected to matching length; Cock et al. 2009), GFF3 (`records`/`Record`/`directives`/`Strand`/`attribute` — 9 tab columns, `##` pragmas, `##FASTA` tail cutoff), BED (`records`/`Record`/`extra` — `chrom start end` + verbatim optional columns, track/browser/comment skips), GenBank flat file (`parse`/`Genbank`/`Locus`/`Feature`/`KeywordLines` — LOCUS header, continuation-aware ACCESSION/DEFINITION, FEATURES key+location pairs, ORIGIN sequence), Stockholm alignments (`parse`/`Stockholm`/`Seq`/`Markup` — `# STOCKHOLM 1.0`, `#=GC/GS/GR` markup, `//` terminator), and Newick trees (`parse`/`Tree`/`Node`/`length_milli` — iterative arena parse, depth-capped, milliunit branch lengths). |
| `sf2` / `dls` / `xi` / `iti` / `pat` / `sbi` / `op2` | Instrument & audio-patch formats: SoundFont 2 (`parse`/`Sf2`/`lists`/`List`/`chunks`/`Chunk`/`info_u16_pair`/`info_str`/`samples` — `RIFF`-`sfbk` with INFO/sdta/pdta LISTs), DLS (`parse`/`Dls`/`chunks`/`version`/`instruments`/`list`/`List` — `DLS ` form, `vers`/`colh` chunks, nested `wvpl`/`lins` lists), FastTracker II `.xi` (`parse`/`Xi`/`sample_for_note`/`sample_header`, `MAGIC`/`HEADER`/`NOTE_MAP`/`NUM_SAMPLES`/`SAMPLE_HEADER` — `Extended Instrument: ` header + 96-note map + sample headers at 0x128), Impulse `.iti` (`parse`/`Iti`/`Nna` — `IMPI` header with NNA/DCT/DCA, pitch-pan, tracker version, 26-byte name at 0x20), GUS `.pat` (`parse`/`Pat`, `MAGIC`/`ID`/`HEADER` — `GF1PATCH110`/`ID#000002` 128-byte header), Sound Blaster `.sbi` (`parse`/`Sbi`/`register`/`carrier_modulator`, `MAGIC`/`HEADER`/`REGS_AT`/`REGS` — `SBI\x1A` + 32B name + 16 OPL bytes), and Doom GENMIDI `.op2` (`parse`/`Op2`/`instrument`/`name`/`flags`, `MAGIC`/`INSTRUMENTS`/`RECORD`/`NAME_LEN` — `#O3_II#` + 175×36B records + 175×32B names). |
| `safetensors` / `gguf` / `pickle` / `npz` / `onnx` / `tflite` / `arff` | ML model & dataset formats: SafeTensors (`parse`/`Safetensors`/`tensors`/`Tensor`/`metadata`/`tensor_data`/`header`, `PREFIX` — u64LE JSON header + `{dtype, shape, data_offsets}` entries, `__metadata__` map), llama.cpp GGUF (`parse`/`Gguf`/`kv`/`get`/`Value`, `MAGIC` — `GGUF` + version + tensor/kv counts + typed value records incl. array walks; floats surface as `FloatBits`), Python pickle (`ops`/`Op`/`Code` — opcode stream: `PROTO`/`FRAME`/`INT`/`LONG`/`BININT*`/`STRING`/`BINUNICODE`/`GLOBAL`/`MEMO`/container ops, `STOP` terminated), NumPy NPZ (`arrays`/`array_data` — `crate::zip` members named `*.npy` parsed via `crate::npy`), ONNX `ModelProto` (`parse`/`Onnx`/`ir_version`/`producer`/`producer_version`/`graph`/`opsets`, `field::*` — thin view over `crate::proto`), TF Lite (`parse`/`Tflite`/`root_vtable`/`root_u32`, `IDENT` — FlatBuffers with `TFL3` file identifier over `crate::flatbuf`), and Weka ARFF (`parse`/`Arff`/`Attribute`/`relation`/`attributes`/`attribute`/`rows` — `@relation`/`@attribute`/`@data` sections, quoted names, `%` comments, `?` missing values). |
| `pkcs12` / `pkcs8` / `sshkey` / `knownhosts` / `kdbx` / `htpasswd` / `netrc` | Credential & key-container formats (parse-only, no cryptography): PKCS#12 PFX (`parse`/`Pkcs12`/`Mac`/`content_type_oid`/`mac`, `oid::*` — `PFX{version, authSafe ContentInfo, macData}` over `crate::der`), PKCS#8 `PrivateKeyInfo` (`parse`/`Pkcs8`/`from_pem`/`algorithm_oid`/`private_key`/`is_rsa`, `oid::*` — version + AlgorithmIdentifier + OCTET STRING key blob, PEM label dispatch), OpenSSH private keys (`parse`/`SshKey`/`is_encrypted`/`private_section`, `MAGIC` — `openssh-key-v1\0` + BE string fields ciphername/kdfname/kdfoptions + public-key list), `known_hosts` (`lines`/`Host`/`Marker` — `[marker] hosts key-type b64 [comment]`, `@cert-authority`/`@revoked`, `|1|` hashed hosts kept raw), KeePass KDBX (`parse`/`Kdbx`/`Field`/`field`/`compression`/`transform_rounds`, `SIG1`/`SIG2_*`/`field::*` — signature pair + u32 version + `{u8 id, len}` header fields, u16/u32 lengths by KDBX3/4), `.htpasswd`/`htdigest` (`entries`/`Entry`/`scheme_of`, `Scheme::*` — `user:hash[:realm]`, `$apr1$`/`$2y$`/`$5$`/`$6$`/`{SHA}`/`{CRYPT}` scheme sniffing), and `.netrc` (`parse`/`Netrc`/`Entry`/`Macdef`/`entry`/`is_default` — `machine`/`default`/`login`/`password`/`account` tokens, `macdef` blocks end at blank line). |
| `epub` / `mobi` / `azw` / `lit` / `fb2` / `kml` / `osm` | E-book & geo-document formats: EPUB OCF (`parse`/`Epub`, `MIMETYPE`/`CONTAINER` — `mimetype` must be ZIP member 0 stored, `container.xml` `rootfile@full-path`), Mobipocket PalmDOC (`parse`/`Mobi`/`is_mobi`/`is_kf8`, `HEADER`/`MOBI_AT`/`BOUNDARY` — 78B header, compression word, `MOBI` marker at record0+16, KF8 `BOUNDARY` record), AZW3 (`parse`/`Azw`/`boundary` — MOBI marker + `BOUNDARY` presence classifies KF8), Microsoft LIT/ITSF (`parse`/`Lit`, `MAGIC` — `ITSF` + version + header_len + two GUIDs + declared u64 length), FictionBook FB2 (`parse`/`Fb2` — `<title-info>` book-title/authors/genres/lang, nested tags stripped), KML (`parse`/`Kml`/`Placemark` — `<Placemark>` name/description/coordinates kept textual), and OpenStreetMap XML (`parse`/`Osm`/`Element`/`Kind`/`tag` — node/way/relation `id` + nested `<tag k v>` pairs). |
| `passwd` / `shadow` / `group` / `fstab` / `crontab` / `utmp` / `hosts` | Unix system/admin files: `/etc/passwd` (`parse`/`Passwd`/`Entry` — strict 7 `:` fields, numeric uid/gid), `/etc/shadow` (`parse`/`Shadow` — 8-9 fields, empty aging fields as `None`), `/etc/group` (`parse`/`Group` — 4 fields + comma member list), `/etc/fstab` (`parse`/`Fstab` — 6 whitespace fields, `#` comments, numeric freq/passno), `crontab` (`parse`/`Crontab`/`Entry` — `NAME=value` env, `@macro` and 5-field schedules), Linux utmp/wtmp (`parse`/`Utmp`, `RECORD` — glibc 384-byte `struct utmp`, LE, NUL-trimmed strings), and `/etc/hosts` (`parse`/`Hosts` — address + name list, `#` comments). |
| `syslog` / `prom` / `graphite` / `influx` / `statsd` / `opentsdb` / `journal` | Observability & metrics protocols: syslog (`parse_line`/`parse`/`Message` — RFC 3164 BSD + RFC 5424 auto-detect, PRI→facility/severity), Prometheus exposition (`parse`/`Exposition`/`Sample`/`Meta` — `# HELP`/`# TYPE`, `name{labels} value [ts]`, values verbatim), Graphite plaintext (`parse`/`Point` — `path value ts`), InfluxDB line protocol (`parse`/`parse_line`/`Line` — `measurement,tags fields [ts]`, escape-aware comma split), StatsD (`parse`/`parse_line`/`Metric` — `name:value|type|@rate|#tags`), OpenTSDB `put` (`parse`/`parse_line`/`Put` — `put metric ts value tag=v...`), and systemd journal export (`parse`/`Journal`/`Entry` — `KEY=VALUE` + `KEY\n<u64le>bytes` binary fields, blank-line separated). |
| `bibtex` / `rst` / `adoc` / `roff` / `texinfo` / `org` / `pod` | Documentation & markup formats: BibTeX `.bib` (`parse`/`Bib`/`Entry`/`get` — `@kind{key, f=v}` + `@string`/`@preamble`, balanced-brace and quoted values), reStructuredText (`parse`/`Rst`/`Section`/`Directive` — underline-char section levels, `.. name::` directives), AsciiDoc (`parse`/`Adoc`/`get` — `=` title, `==`+ sections, `:attr:` values), roff/man (`parse`/`Roff`/`Req` — `.XX args` control lines, `.\"` comments), Texinfo (`parse`/`Texinfo` — `@node`/`@chapter`/`@end`-paired block stack), Org-mode (`parse`/`Org`/`Heading` — `*` levels, `#+KEY:` keywords, TODO keywords, `BEGIN_`/`END_` blocks), and Perl POD (`parse`/`Pod` — `=headN`, `=item`, `=begin`/`=end`, `=cut`). |
| `po` / `ts` / `xliff` / `resx` / `arb` / `strings` / `ftl` | i18n/l10n formats: Gettext PO (`parse`/`Po`/`Entry` — `#`/`#,` comments & flags, `msgid`/`msgid_plural`/`msgstr`/`msgstr[n]`/`msgctxt`, multiline `"..."` continuations), Qt Linguist `.ts` (`parse`/`Ts`/`Context`/`Message` — `<source>`/`<translation>`/`numerusform`, `type="unfinished"`), XLIFF 1.2 (`parse`/`Xliff`/`File`/`Unit` — `trans-unit` source/target/note), .NET `.resx` (`parse`/`Resx`/`Entry` — `data name` + value/comment), Flutter ARB (`parse`/`Arb`/`Entry` — JSON reusing `json` module, `@@locale`, `@key` metadata with `placeholders`), Apple `.strings` (`parse`/`Strings` — `"k" = "v";`, `//` `/* */` comments, `\uXXXX` escapes), and Mozilla Fluent `.ftl` (`parse`/`Ftl`/`Message` — `id = v` messages, `-id` terms, indented `.attr` and continuation lines). |
| `torrent` / `sfv` / `pls` / `xspf` / `lrc` / `ccd` / `nrg` | Distribution & media sidecar formats: `.torrent` metainfo (`parse`/`Torrent`/`TorrentFile` — BEP 3 bencode via `bencode` module, `announce-list` tier flattening, single/multi-file), `.sfv` CRC-32 verify lists (`parse`/`Sfv`/`SfvEntry` — `;` comments, space-containing names), `.pls` playlists (`parse`/`Pls`/`PlsEntry` — `[playlist]` section, `FileN`/`TitleN`/`LengthN` triples), `.xspf` XML playlists (`parse`/`Xspf`/`Track` — location/title/creator/album), `.lrc` synced lyrics (`parse`/`Lrc`/`LrcLine` — `[mm:ss.xx]` stamps to ms, `key:value` meta, `[offset:]`), CloneCD `.ccd` (`parse`/`Ccd`/`Section` + `get` — `[Section]`/`Key=Value`), and Nero `.nrg` (`parse`/`Nrg`/`Chunk` — `NERO`/`NER5` footer + `id4+size` chunk chain to `END!`). |
| `mhd` / `mrc` / `edf` / `jdx` / `mzml` / `vtk` / `xyz` | Scientific & medical measurement formats: MetaImage `.mhd` (`parse`/`Mhd`/`get` — `key = value`, `NDims`/`DimSize`/`ElementType`/`ElementDataFile`), MRC/CCP4 EM map (`parse`/`Mrc`/`data_at` — 1024B LE header, `MAP ` magic, cell floats as raw bits), EDF biosignals (`parse`/`Edf` — 256B fixed header + `ns×16B` labels, num_records may be -1), JCAMP-DX (`parse`/`Jdx`/`get` — `##LABEL=value` + continuation join), mzML (`parse`/`Mzml`/`Spectrum` — `version`, `spectrumList count`, per-spectrum binaryDataArrayList count), VTK legacy (`parse`/`Vtk` — banner version, ASCII/BINARY, `DATASET`/`DIMENSIONS`/`POINTS`), and XYZ molecules (`parse`/`Xyz`/`Atom` — count+comment+`El x y z`, coords as integer ×10⁶ micro-units). |
| `lcov` / `junit` / `sarif` / `cobertura` / `checkstyle` / `nunit` / `gcov` | Test & coverage report formats: LCOV tracefile (`parse`/`Lcov`/`LcovFile` — `TN:`/`SF:`/`FN:`/`FNDA:`/`DA:`/`LF:`/`LH:`/`end_of_record`), JUnit XML (`parse`/`Junit`/`Case`/`Verdict` — testsuite attrs, `<testcase>` + failure/error/skipped children), SARIF 2.1.0 (`parse`/`Sarif`/`Run`/`Result_` — `json` module reuse: version, tool.driver.name, ruleId/level/message/artifact uri), Cobertura XML (`parse`/`Cobertura`/`Class` — `<coverage line-rate>` verbatim rates, `<class>` + `<line number hits>`, `<method>` names), Checkstyle XML (`parse`/`Checkstyle`/`File`/`Finding` — `<file name>` + `<error line column severity message source/>`), NUnit (`parse`/`Nunit`/`TestCase` — v2 `<test-results>` + v3 `<test-run>`, `<test-case name executed result>`), and gcov text (`parse`/`Gcov`/`GcovLine` — `count:line:code` rows, `-`/`#####`/`=====`/`$$$$$` counts, `Source:`/`Graph:` meta lines). |
| `mavlink` / `ubx` / `sbus` / `ntp` / `obd` / `candump` / `ais` | Wire & embedded protocols: MAVLink v1/v2 (`parse`/`Frame`/`Version`/`crc_mcrf4xx` — `0xFE`/`0xFD` framing, u24 msgid, X.25 CRC helper), u-blox UBX (`parse`/`Ubx`/`checksum`/`payload`/`checksum_ok` — `B5 62` sync, Fletcher-8 over class..payload), FrSky SBUS (`parse`/`Sbus` — 25B frame `0x0F`, 16×11-bit LE-unpacked channels, flag byte → ch17/18/frame_lost/failsafe), NTP RFC 5905 (`parse`/`Ntp`/`Timestamp`/`leap`/`version`/`mode` — 48B header, timestamps as `{seconds, fraction}` ints), OBD-II (`decode_response`/`Response`/`is_request_id`/`is_response_id`/`mode01_formula` — ISO-TP single-frame `len mode pid data`, positive `+0x40` vs `7F` negative), candump logs (`parse`/`parse_line`/`CanFrame` — `(ts) iface id [dlc] data` and `id#data`/`id#R` forms), and AIS (`parse`/`Ais`/`sixbit`/`msg_type`/`field` — `!AIVDM`, `*hh` XOR checksum, 6-bit ASCII armoring, MSB-first bit extraction). |
| `ris` / `medline` / `csljson` / `endnote` / `jats` / `mods` / `coins` | Bibliographic & citation formats: RIS (`parse`/`Ris`/`RisEntry`/`get` — `TY  - ` .. `ER  - ` records, continuation lines folded), PubMed MEDLINE (`parse`/`Medline`/`Entry`/`get`/`get_all` — `TAG- value`/`TAG - value`, 6-space continuations, blank-line separators), CSL-JSON (`parse`/`CslJson`/`Item`/`Name` — `json` module reuse: type/id/title/author/issued.date-parts year/container-title, bare object = single item), EndNote XML (`parse`/`Endnote`/`Record` — `<record>` + `ref-type name`, `<titles>`, `<contributors>`, `<dates><year>`), JATS (`parse`/`Jats`/`Author`/`id` — `<article-meta>`: `article-id pub-id-type`, `<article-title>` markup-stripped, `<contrib contrib-type="author">` surname/given), MODS (`parse`/`Mods`/`identifier` — `<titleInfo>` title+subTitle, `<name><namePart>`, `<identifier type>`, `<dateIssued>`), and COinS (`parse`/`Coins`/`get` — `Z3988` span title or raw query, `ctx_ver`/`rft_val_fmt`, percent-decoded `k=v` pairs). |
| `gcode` / `off` / `step` / `iges` / `amf` / `threemf` / `x3d` | Manufacturing & 3D-printing formats: G-code (`parse`/`Gcode`/`Line`/`get`/`command` — letter-word lines, `;`/`()`/`*` comments stripped, values verbatim), OFF mesh (`parse`/`Off` — `OFF`/`STOFF` magic, `nv nf ne` counts, coords as ×10⁶ micro-units, `n i j k` faces with bounds check), STEP Part 21 (`parse`/`Step`/`Entity` — `ISO-10303-21;`/`HEADER;`/`DATA;`, `#id = KIND(args)` entities, `FILE_SCHEMA`/`FILE_NAME`), IGES (`parse`/`Iges`/`Record`/`count`/`terminate` — 80-col records, col-73 section letter S/G/D/P/T, T-section counts), AMF ISO/ASTM 52915 (`parse`/`Amf`/`Object` — `<amf unit>`, per-object `<vertex>`/`<triangle>` tallies, `<vertices` vs `<vertex` boundary), 3MF (`parse`/`ThreeMf` — OPC zip via `zip` module, `3D/3dmodel.model` part, `<object>` count + `<build><item objectid>`), and X3D XML (`parse`/`X3d`/`count` — `<X3D profile>`, per-element tallies inside `<Scene>`). |
| `tcx` / `fit` / `geojson` / `wkb` / `topojson` / `pmtiles` / `hgt` | Geo, activity, and map-tile formats: TCX activity XML (`parse`/`Tcx`/`Activity`/`Trackpoint` — `Sport` attr, per-trackpoint time/lat/lon/alt/bpm, all positions verbatim strings), Garmin FIT binary (`parse`/`Fit`/`crc16` — 12/14-byte `.FIT` header, definition/data record headers, FIT CRC-16 folded by hand), GeoJSON RFC 7946 (`parse`/`GeoJson`/`Feature` — `json` reuse, Feature/FeatureCollection/bare-geometry roots, coords verbatim `Json`), WKB (`parse`/`WkbGeom`/`Wkb` — endian byte + type code, EWKB flag bits and ISO +1000/2000/3000 Z/M conventions masked into booleans), TopoJSON (`parse`/`TopoJson` — `Topology` root, `objects` name list, arc count, `transform` scale/translate), PMTiles v3 (`parse`/`Pmtiles` — 127-byte `PMTiles`+version header, all u64 offsets/lengths, `*_e7` fixed-point bounds), and SRTM `.hgt` elevation tiles (`parse`/`Hgt`/`at` — square BE i16 grid, side from byte count via integer isqrt). |
| `dhcp` / `radius` / `bgp` / `lldp` / `vrrp` / `stp` / `igmp` | Network protocols II: DHCP/BOOTP (`parse`/`Dhcp`/`Option_` — 236B fixed header, `0x63825363` cookie, option TLV scan tolerant of truncation), RADIUS (`parse`/`Radius`/`Attr` — `code id len` + 16B authenticator + attr TLVs, `len` must equal wire size), BGP-4 (`parse`/`Bgp`/`Kind` — 16B `0xFF` marker, len 19..=4096, OPEN body decoded to version/AS/hold/ID), LLDP (`parse`/`Lldp`/`Tlv` — `type:7|len:9` header, end-TLV 0), VRRP (`parse`/`Vrrp` — v2/v3 nibble, vrid/priority/count_ip, address vector), STP (`parse`/`Stp`/`Kind` — proto-0 + version + BPDU type, Config/RST fields to bridge IDs + timers), and IGMP (`parse`/`Igmp`/`Kind`/`checksum_ok` — query/report/leave types, RFC 1071 fold verification, v3 query S/QRV + sources). |
| `modbus` / `bacnet` / `canopen` / `mbus` / `knx` / `s7` / `ethercat` | Industrial & fieldbus protocols: Modbus (`parse_tcp`/`ModbusTcp` + `parse_rtu`/`ModbusRtu`/`crc16` — MBAP header with proto=0 + len exact match, RTU poly-0xA001 CRC verified), BACnet/IP (`parse`/`Bacnet`/`PduType` — `0x81` BVLL, NPDU version gate, APDU upper-nibble PDU types), CANopen (`parse`/`CanOpen`/`Func`/`nmt_command` — COB-ID>>7 function groups TPDO/RPDO/SDO/heartbeat, node = &0x7F), wired M-Bus (`parse`/`Frame`/`Short`/`Long` — `0xE5` ACK, `0x10` short, `0x68 L L 0x68` long, sum-mod-256 checksum), KNXnet/IP (`parse`/`KnxIp`/`Service` — `06 10` header + BE service id + total-len check), S7comm (`parse`/`S7`/`Rosctr` — TPKT `03 00` + COTP DT `F0` + `0x32` header, param/data lengths, Ack error class/code), and EtherCAT (`parse`/`EtherCat`/`Datagram` — ethertype `0x88A4`, `len:11|type:4` header, datagram chain with `more` flag + WKC). |
| `ccsds` / `mseed` / `segy` / `sac` / `bufr` / `su` / `pds` | Space & Earth-science data formats: CCSDS space packets (`parse`/`Ccsds`/`Kind`/`SeqFlag` — version=0 gate, TM/TC type, APID, seq flags + count, declared payload len), miniSEED (`parse`/`Mseed`/`station`/`rate_product` — 48B fixed header, seq/station/loc/chan/net, BCD-free integer time, rate factor×multiplier signed per SEED rules), SEG-Y (`parse`/`Segy`/`SampleFormat` — 3200+400B headers, BE ints, format→bytes), SAC (`parse`/`Sac` — endianness detected via nvhdr@304, npts@316, floats kept as raw bits), WMO BUFR (`parse`/`Bufr` — `BUFR`+u24 len+edition 3/4, section-1 + optional-sec2 flag, `7777` trailer), Seismic Unix (`parse`/`Su` — 240B trace header LE, tracl/ns/dt, whole-trace count), and NASA PDS3 labels (`parse`/`Pds`/`Assign`/`Object`/`get` — ODL `KEY = value`, `OBJECT`/`END_OBJECT` + `GROUP`/`END_GROUP` spans, mandatory `PDS_VERSION_ID`+`END`). |
| `au` / `wv` / `tta` / `dsf` / `rf64` / `mp3` / `ape` | Audio file formats: Sun/NeXT `.au` (`parse`/`Au`/`Encoding` — `.snd` magic, BE header, encoding-id map, `0xFFFFFFFF` unknown size), WavPack (`parse`/`Wv`/`bits_per_sample`/`is_mono` — `wvpk` 32B block header, declared size must fit, flag bits for bps/mono), True Audio (`parse`/`Tta` — `TTA1` + format=1 gate + channels/bits/rate/data-len), DSF (`parse`/`Dsf` — `DSD ` 28B chunk + `fmt ` 52B chunk + optional `data`), RF64 (`parse`/`Rf64` — `RF64`/`BW64` + `0xFFFFFFFF` size + mandatory `ds64` u64 fields), MP3 (`parse`/`Mp3`/`Version`/`Layer` — `0xFFE` sync, version/layer/bitrate-table lookup, computed `frame_len`), and Monkey's Audio (`parse`/`Ape` — `MAC ` descriptor + APE header, version>=3980 gate, frames/blocks/rate). |
| `gerber` / `excellon` / `hpgl` / `pcl` / `zpl` / `escpos` / `afp` | Printer, plotter & PCB-fab formats: RS-274X Gerber (`parse`/`Gerber`/`Op` — `%MO`/`%FS`/`%AD` parameter blocks, D01/D02/D03 draw/move/flash with modal repeat, `M02` end), Excellon drill (`parse`/`Excellon`/`Tool`/`Hole` — `M48` header, METRIC/INCH, `TnC` tools, `X..Y..` hits, `M30`), HP-GL (`parse`/`Cmd`/`HpglCmd` — 2-letter commands + int params, `LB` ETX text), PCL 5 (`parse`/`Pcl`/`PclCmd`/`Group` — `ESC`+param+group+value+term with lowercase chaining, `ESC %` mode select), ZPL II (`parse`/`Zpl`/`ZplCmd`/`Cmd` — `^XA`..`^XZ` envelope, caret/tilde commands, comma params), ESC/POS (`parse`/`EscPos`/`Op` — `ESC @` init, `ESC a/E/!/d` args, `GS V` cut incl. feed-and-cut extra byte, `ESC p` drawer), and AFP/MODCA (`parse`/`Afp`/`Field`/`Id` — `0x5A`+len+3B id record chain, Begin/End group ids). |
| `mht` / `maildir` / `mailcap` / `desktop` / `urlencode` / `htaccess` / `webloc` | Mail, desktop & web glue formats: MHTML (`parse`/`Mht`/`Part` — `multipart/related` boundary from the top `Content-Type`, per-part headers + `Content-Location`, bodies verbatim), Maildir names (`parse_name`/`Name`/`Flag` — `unique:2,<flags>` canonical-order check, `D/F/P/R/S/T`), mailcap RFC 1524 (`parse`/`Entry`/`lookup` — `;` fields, bare flags vs `name=value`, wildcard subtypes, `\` continuation), freedesktop `.desktop` (`parse`/`Desktop`/`Entry`/`get`/`get_locale` — groups, `key[locale]` split), form urlencoding (`decode`/`parse`/`get` — `+`/`%XX`, strict bad-triplet rejection, `&`/`;` separators), Apache `.htaccess` (`parse`/`Htaccess`/`Directive`/`find` — `<Section>` containers, `#` comments, `\` continuation), and macOS `.webloc` (`parse`/`Webloc` — plist XML/binary via `plist`, plus INI `[InternetShortcut] URL=` fallback). |
| `pcf` / `afm` / `fnt` / `fon` / `pfm` / `otf` / `sfd` | Font formats II: X11 PCF (`parse`/`Pcf`/`Table`/`Kind`/`find`/`data` — `\x01fcp` + 16B `{type,format,size,offset}` directory, bounds-checked), Adobe Font Metrics (`parse`/`Afm`/`CharMetric`/`get` — `StartFontMetrics` globals + `StartCharMetrics` `C/WX/N/B` fields), Windows bitmap FNT (`parse`/`Fnt` — WINFNTHEADER LE, version 0x200/0x300), FON resource container (`parse`/`Fon`/`Res` — NE resource-table walker for `RT_FONT`/`RT_FONTDIR`, sector-shift sizes), Printer Font Metrics (`parse`/`Pfm` — 117B `PFMHEADER` LE), OpenType/CFF (`parse`/`Otf`/`Cff`/`font_names` — `ttf` reuse + `OTTO`/`typ1` gate + CFF header/Name INDEX), and FontForge SFD (`parse`/`Sfd`/`Char`/`get`/`find_char` — `SplineFontDB:` header keys, `BeginChars`, `StartChar`/`Encoding`/`Width`/`EndChar` blocks). |
| `uimage` / `bootimg` / `sparse` / `ubi` / `jffs2` / `trx` / `imx` / `cramfs` | Embedded & firmware image formats: U-Boot uImage (`parse`/`UImage` — `0x27051956` BE header, zeroed-field `hcrc` check, `size` bounds), Android boot.img (`parse`/`BootImg`/`os_version` — `ANDROID!`, kernel/ramdisk/second regions, packed OS version decode), Android sparse (`parse`/`Sparse`/`Chunk`/`Kind` — `0xED26FF3A`, RAW/FILL/DONT_CARE/CRC32 chunk tiling), UBI (`parse`/`Ubi`/`vid_present` — `UBI#` EC header + `hdr_crc` + `UBI!` VID probe), JFFS2 (`parse`/`Jffs2`/`Node`/`Kind` — `{0x1985,type,totlen,hdr_crc}` chain, erased `0xFF` tail), OpenWrt TRX (`parse`/`Trx` — `HDR0` + len + CRC32 over 12..len, flag/ver split, 3 partition offsets), NXP i.MX IVT (`parse`/`Ivt`/`boot_data`/`BootData` — `0xD1`+len 0x20+v0x4x, entry/dcd/self/csf pointers), and cramfs (`parse`/`Cramfs` — `0x28CD3D45` + `"Compressed ROMFS"`, embedded root inode `mode|uid / size|gid / namelen|offset` unpack). |
| `pyc` / `llvmbc` / `jks` / `odex` / `sourcemap` / `dwarf` / `msf` | Runtime & build artifact formats: CPython `.pyc` (`parse`/`Pyc`/`magic_low`/`hash_based` — `0x0D0A` low magic, `flags` @4, timestamp+size or hash @8), LLVM bitcode (`parse`/`LlvmBc`/`Form` — raw `BC\xC0\xDE` or Apple `0x0B17C0DE` wrapper locating the stream), Java KeyStore (`parse`/`Jks`/`Entry` — `0xFEEDFEED` BE, alias/certs walk, trailing 20B digest space), Android ODEX (`parse`/`Odex` — `dey\n`+version+checksum, dex/deps/opt regions), Source Map v3 (`parse`/`SourceMap`/`Segment` — `json` reuse + base64-VLQ `mappings` delta decode), DWARF `.debug_info` (`parse`/`Unit`/`DWARF64_SENTINEL` — unit headers for v2-v5, DWARF32/64), and PDB MSF 7.00 (`parse`/`Msf` — 32B magic, page_size 512-4096, dir/block-map pages). |
| `uasset` / `fsb` / `pck` / `unityfs` / `roq` / `bik` / `xnb` | Game engine asset formats II: UE4 package (`parse`/`Uasset`/`CustomVersion` — `0x9E2A83C1` LE tag + legacy/file versions + guid custom-version table), FMOD FSB5 (`parse`/`Fsb` — `FSB5` + 60B header, headers/names/data region tiling), Godot PCK (`parse`/`Pck` — `GDPC` + 164B header + file_count), UnityFS bundle (`parse`/`UnityFs` — `UnityFS\0` BE, version 6/7 + unity_version/revision cstrings + block sizes + flags), id RoQ video (`parse`/`Roq`/`Chunk`/`Kind` — `{0x1084,0xFFFFFFFF,0}` magic chunk + `{id,size,arg}` chain + `0x1001` w/h), RAD Bink (`parse`/`Bik` — `BIK`+version letter + file_size-8 + frames/wh/fps/audio_tracks), and XNA `.xnb` (`parse`/`Xnb`/`compressed` — `XNB` + `w`/`x`/`m` platform + flags bit7 compression + size checks). |
| `gitpack` / `gitidx` / `revlog` / `svndump` / `cvsrcs` / `fossil` / `bundle` | VCS internals: Git pack (`parse`/`Pack`/`ObjType`/`entry_header` — `PACK`+v2/3 + type:3|size varint entry headers), Git pack idx v2 (`parse`/`Idx` — `\xFFtOc` + 256 monotone fanout + sha/crc/offset tables bounds), Mercurial revlog (`parse`/`Revlog`/`Entry` — 64B entries, version word in entry0), svnadmin dump (`parse`/`SvnDump`/`Node` — format-version + Revision/Node-path blocks + Content-length payloads), RCS `,v` (`parse`/`Rcs` — admin `key;` section + revision-number index until `desc`), Fossil artifact (`parse`/`Fossil`/`Card` — card letters, D/U required, W payload consumed, Z trailer), and Git bundle (`parse`/`Bundle` — `# vN git bundle` + prerequisites + refs + `PACK` offset). |
| `mcr` / `gci` / `vms` / `dsv` / `srm` / `eep` / `fla` | Console save/memory formats: PS1 memory card (`parse`/`Mcr`/`Save`/`State` — `MC` + 15 XOR-checked dir frames + next_block chains), GameCube .gci (`parse`/`Gci` — 64B dentry + block_count×8KiB fit), Dreamcast .vms (`parse`/`Vms`/`FileType`/`is_game` — 0x33/0xCC + `NAME.SAV` + 512B blocks), DeSmuME .dsv (`parse`/`Dsv`/`is_dsv` — 122B `|<--Snip` footer + raw_len match), raw SRAM (`parse`/`Srm`/`Kind` — size-class + fill per-mille), N64 EEPROM (`parse`/`Eep`/`Chip` — 512/2048B + erased-page count), and N64 FlashRAM (`parse`/`Fla` — 128KiB + ASCII game code @8). |
| `mft` / `usnjrnl` / `evt` / `recbin` / `jumplist` / `hiberfil` / `crashdump` | Windows forensic artifacts: NTFS FILE record (`parse`/`Mft`/`Attribute` — USA bounds + attr chain until `0xFFFFFFFF`), USN journal (`parse_record`/`UsnRecord` — v2/v3 field layouts + UTF-16 name window), legacy event log (`parse`/`Evt`/`Event` — `[len][LfLe][body][len]` frames + 48B header record), `$Recycle.Bin` `$I` (`parse`/`RecBin` — v1 544B fixed / v2 len-prefixed UTF-16 path), jumplist (`parse`/`JumpList`/`hex_stream_id` — `ole` container, `DestList` + hex stream ids), hiberfil (`parse`/`Hiberfil`/`State` — HIBR/WAKE/RSTR/0 signatures), and crash dump (`parse`/`CrashDump` — `PAGE`+`DU64`/`DUMP`, bugcheck @0x38, dump_type @0xF98). |
| `mqtt` / `coap` / `stun` / `sip` / `rtsp` / `rtp` / `llmnr` | Network protocols vol.3 (messaging/media): MQTT (`parse`/`Mqtt`/`Type` — type nibble + remaining-length varint + CONNECT variable header), CoAP (`parse`/`Coap`/`OptionHdr` — v1 header + token + 13/14 extended option walk + `0xFF` payload marker), STUN (`parse`/`Stun`/`Attr` — `0x2112A442` cookie + method/class split + 4B-aligned TLVs), SIP (`parse`/`Sip` — INVITE-style request vs `SIP/2.0` response + headers + Content-Length fit), RTSP (`parse`/`Rtsp` — same shape + CSeq), RTP (`parse`/`Rtp` — v2 header + CSRC list + extension), and LLMNR (`parse`/`Llmnr` — DNS wire format minus RD/RA/CD flags, via `dns`). |
| `fix` / `iso8583` / `ofx` / `qif` / `mt940` / `ach` / `edi` | Financial and banking message formats: FIX (`parse`/`Fix` — `tag=value` SOH fields + `10=` checksum mod 256), ISO 8583 (`parse`/`parse_hex`/`Iso8583` — MTI digits + 8/16-byte bitmap to present field numbers), OFX (`parse`/`Ofx` — SGML `KEY:VALUE` headers + depth-1 `<OFX>` aggregates), QIF (`parse`/`Qif`/`Section`/`Record` — `!Type:` sections + `^` records), MT940 (`parse`/`Mt940`/`Field` — `:TAG:` SWIFT statement fields), ACH (`parse`/`Ach`/`Record` — NACHA 94-byte records, type codes 1/5/6/7/8/9 + `094`/`10`/`1` tail), and EDIFACT (`parse`/`Edi`/`Segment` — `UNA` service string + escaped `+/:` delimiters, UNB..UNZ). |
| `psd` / `xcf` / `djvu` / `jxl` / `odf` / `heif` / `hdr` | Image & document container internals: PSD/PSB (`parse`/`Psd`/`ColorMode` — `8BPS` + channels/depth/mode), GIMP XCF (`parse`/`Xcf` — `gimp xcf vNNN` + precision), DjVu IFF85 (`parse`/`Djvu`/`Chunk` — `FORM AT&T` + DJVU/DJVM/DJVI/THUM subkind + chunk walk), JPEG XL (`parse`/`Jxl`/`JxlBox`/`Form` — `FF0A` codestream vs `JXL ` box container), ODF (`inspect`/`Odf`/`Kind` — first `mimetype` stored member + OASIS mimetype), HEIF (`parse`/`Heif`/`Family` — `ftyp` brand to HEIC/AVIF/MIF family), Radiance HDR (`parse`/`Hdr` — `#?RADIANCE` + `FORMAT=` + `-Y h +X w`). |
| `dockerfile` / `procfile` / `systemd` / `ninja` / `makefile` / `pkgbuild` / `spec` / `hcl` | IaC & build description formats: Dockerfile (`parse`/`Dockerfile`/`Instruction`/`Kind` — continuations + FROM/EXPOSE/ENV extraction), Procfile (`parse`/`Procfile`/`Entry` — `name: cmd` lowercase names), systemd units (`parse`/`Unit`/`Directive` — `[Section]` + `Key=Value` + `get()`), ninja (`parse`/`Ninja`/`Rule`/`Edge` — rules + `build out: rule in | impl || order`), Makefile (`parse`/`Makefile`/`Rule`/`Assign` — `=`/`:=`/`?=`/`+=` + targets + tab recipes), PKGBUILD (`parse`/`Pkgbuild` — scalars + `(...)` arrays + `fn() {}` skipping), RPM .spec (`parse`/`Spec`/`Section` — preamble tags + `%prep`/`%build`/`%files` sections), HCL (`parse`/`Hcl`/`Block` — `type "label" {}` nested blocks + attrs). |
| `cif` / `mol` / `cml` / `fchk` / `cube` / `poscar` / `gro` | Computational chemistry & crystallography formats: CIF/mmCIF (`parse`/`Cif`/`Block`/`Loop`/`num` — `data_` blocks, `loop_` columns, `;` text fields, `(su)`-stripping `num`), MDL Molfile V2000 (`parse`/`Mol`/`Atom`/`Bond` — fixed-width counts/atom/bond blocks + `M`-properties), CML (`parse`/`Cml`/`Molecule` — `<atomArray>`/`<bondArray>` attributes, x2/y2/x3/y3/z3 micro-coords), Gaussian fchk (`parse`/`Fchk`/`Field`/`int` — `task method basis` header + `N=` array fields), Gaussian cube (`parse`/`Cube` — comments + natoms + axis vectors + atoms + voxel count, exponent literals OK), VASP POSCAR (`parse`/`Poscar` — scale + lattice + symbols/counts (VASP4/5) + selective + Direct/Cartesian positions), Gromacs .gro (`parse`/`Gro`/`Atom` — fixed-width `resid resname name nr x y z [v]` + box line). |
| `rdb` / `resp` / `sst` / `ldblog` / `mdb` / `gdbm` / `bdb` | Database & storage-engine internals: Redis RDB (`parse`/`Rdb`/`Db`/`Entry` — `REDISnn` + aux/selectdb/resize/expire opcodes + 6/14/32/64-bit + int/LZF string lengths, container element counts), RESP2/RESP3 wire (`parse`/`V` — all 13 type bytes incl. verbatim/blob-error/map/set/push, depth-capped), LevelDB sstable (`parse`/`Sst`/`Handle` — `0xdb4775248b80fb57` footer + block-handle index walk), LevelDB/RocksDB log (`parse`/`Log` — 32KiB blocks + FULL/FIRST/MIDDLE/LAST reassembly), LMDB meta pages (`parse`/`Mdb`/`Meta`/`DbInfo` — `0xBEEFC0DE`, newest-txnid selection), GDBM (`parse`/`Gdbm` — `0x13579ACE/CF` both endians + header geometry), Berkeley DB meta (`parse`/`Bdb`/`Kind` — `0x00053162` + pagesize/type/free/uid). |
| `aiken` / `gift` / `qti` / `imscc` / `xapi` / `opml` / `apkg` | Education & quiz formats: Moodle Aiken (`parse` — stem/`A.`/`ANSWER:` blocks), Moodle GIFT (`parse` — `::title::`/`{= ~}`/`%pct%`/`#numeric`/escapes), IMS QTI (`parse` — assessmentItem + simpleChoice + correctResponse), IMS Common Cartridge manifest (`parse` — item tree depth + resource table), xAPI (`parse` — actor/verb/object + score.scaled → ppm integers), OPML (`parse` — nested outline depth + rss xmlUrl), Anki `.apkg` (`parse` — zip member + collection.anki2 + media JSON map). |
| `ipk` / `snap` / `appimage` / `pkg` / `msi` / `nuget` / `flatpak` | Package distribution formats: opkg `.ipk` (`parse`/`Ipk` — `ar` members `debian-binary`+`control.tar.*`+`data.tar.*` + compression suffix), snap (`parse`/`Snap`/`Compression` — SquashFS `hsqs` superblock + `meta/snap.yaml` heuristic), AppImage (`parse`/`AppImage`/`Kind` — ELF + `AI\x02`/`\x03` stamp at `e_ident[8..11]`), macOS `.pkg` (`parse`/`Pkg` — `xar` heap `PackageInfo`/`Payload`/`Distribution` detection), Windows `.msi` (`parse`/`Msi` — `ole` directory `_Tables`/`_StringPool`/`SummaryInformation` streams), NuGet `.nupkg` (`parse`/`Nuget` — `zip` `[Content_Types].xml` + root `.nuspec` `<id>`/`<version>`), Flatpak refs (`parse`/`Flatpak`/`Kind` — `ini` `[Flatpak Ref]`/`[Flatpak Bundle]`/`[Flatpak Repo]` + Name/Branch/Url/GPGKey). |
| `docx` / `xlsx` / `pptx` / `vsdx` / `xps` / `jar` / `kmz` | Office & ZIP-based document packages: WordprocessingML `.docx`/`.docm` (`parse`/`Docx` — `word/document.xml` required, `<w:p` count, styles/media/core-props, `vbaProject.bin` macro flag, `dc:title`), SpreadsheetML `.xlsx` (`parse`/`Xlsx` — `xl/workbook.xml` + `<sheet name>` list, sheet/sharedStrings/styles/calcChain parts, macro flag), PresentationML `.pptx` (`parse`/`Pptx` — `ppt/presentation.xml`, slide/master/notes counts, `<p:sldSz>` EMU size), Visio `.vsdx` (`parse`/`Vsdx` — `visio/document.xml`, page/master counts), OpenXPS `.xps`/`.oxps` (`parse`/`Xps` — `FixedDocSeq.fdseq` or `[0].piece` + `.fpage` count), Java `.jar` (`parse`/`Jar` — `META-INF/MANIFEST.MF` required, RFC-style folded manifest `Main-Class`/`Automatic-Module-Name`, class/signed/multi-release/modular flags), and Google Earth `.kmz` (`parse`/`Kmz` — root `*.kml` member, `<name>`/`<Placemark>` counts, `files/` resources). |
| `gre` / `esp` / `ospf` / `rip` / `pim` / `smb2` / `snmp` | Network protocols vol.4 (tunneling/routing/directory): GRE (RFC 2784/2890 — `parse`/`Gre` — flag-driven C/K/S optional fields + payload offset), IPsec ESP (RFC 4303 — `parse`/`Esp` — SPI + seq + trailer pad/next-header detection), OSPFv2/v3 (RFC 2328/5340 — `parse`/`Ospf`/`Kind` — len-fits-buffer, LSU `lsa_count`), RIPv2 (RFC 2453 — `parse`/`Rip`/`Route`/`Command` — 20-byte entries, metric, auth family 0xFFFF), PIMv2 (RFC 4601 — `parse`/`Pim`/`Kind` — version-2 nibble + RFC 1071 checksum check), SMB2 (MS-SMB2 — `parse`/`Smb2`/`Command` — `\xFESMB` + structure_size 64 + flags/msg/session IDs), and SNMP (RFC 1157/3416/3412 — `parse`/`Snmp`/`Pdu`/`Version` — minimal BER TLV walk: SEQUENCE → version → community → PDU tag). |
| `crl` / `csr` / `p7b` / `ocsp` / `spf` / `dkim` / `dmarc` | PKI, signatures & email auth: X.509 CRL (RFC 5280 — `parse`/`Crl` — tbsCertList fields + revoked serial list), PKCS#10 CSR (RFC 2986 — `parse`/`Csr` — cri + signature alg OID + attributes flag), PKCS#7/CMS ContentInfo (RFC 5652 — `parse`/`P7b`/`Kind` — content-type OID classification), OCSP response envelope (RFC 6960 — `parse`/`Ocsp`/`Status` — ENUMERATED status + BasicOCSPResponse detection), SPF TXT (RFC 7208 — `parse`/`Spf`/`Term`/`Qualifier`/`Mechanism` — qualifier+mechanism terms, trailing `all`), DKIM key records & `DKIM-Signature:` (RFC 6376 — `parse`/`parse_key_record`/`Dkim` — `tag=value` lists, `p=` pubkey), DMARC (RFC 7489 — `parse`/`Dmarc`/`Policy` — `v=DMARC1` first-tag rule, `p=` policy, `pct` bounds). |
| `casbin` | Casbin model.conf/policy.csv (`[request_definition]`/`r,p,e,m` 定義行、`p,g` CSV 行) |
| `cedar` | AWS Cedar policy (`permit`/`forbid`+`principal`/`action`/`resource` scope+`when`/`unless`) |
| `cloudcustodian` | Cloud Custodian policies.yaml (`policies:` + `- name:`/`resource:`/`filters:`/`actions:`) |
| `openfga` | OpenFGA DSL (`schema 1.1`/`type`/`relations`/`define`/`condition`) |
| `rego` | OPA Rego (`package`/`import`/rule head/`if`/`some`/`every`) |
| `sentinel` | HashiCorp Sentinel (`import`/`param`/`const`/`main = rule`/`when`) |
| `xacml` | XACML XML (`<Policy>`/`<PolicySet>`/`<Rule>`/`<Target>`/`<AttributeDesignator>`) |
| `apacheconf` | Apache `httpd.conf`: `<VirtualHost>`/`<Directory>` コンテナ、`LoadModule`/`DocumentRoot` ディレクティブ、`<IfModule>` 分類、`#` コメントのセンサス。 |
| `caddyfile` | Caddyfile: サイトブロック(`host {`)、`reverse_proxy`/`file_server`/`php_fastcgi` 等ディレクティブ、`@name`/`(name)` マッチャ、`#` コメントのセンサス。 |
| `cherokee` | Cherokee `cherokee.conf`: `vserver!N!key`/`source!N!key`/`icons!key`/`rule!N!key`/`mime!`/`config!`/`admin!` 名前空間 vs 素の `key = value`、`#`/`;` コメントのセンサス。 |
| `h2oconf` | H2O `h2o.conf`: `listen:`/`hosts:`/`paths:`/`ssl:`/`access-log:` 系キー、`"/path":` パススコープ、`- ` リスト項目のセンサス。 |
| `hiawatha` | Hiawatha `hiawatha.conf`: `VirtualHost`/`Binding`/`Directory`/`FastCGIserver`/`UrlToolkit`/`CGIhandler`/`Thread` ブロック vs `key = value` 設定のセンサス。 |
| `lighttpd` | lighttpd.conf: `=`/`+=` 代入、`$HTTP["host"]`/`else` 条件ブロック、`include`/`include_shell`、`#` コメントのセンサス。 |
| `unitconf` | NGINX Unit `conf.json`: `listeners`/`routes`/`applications`/`upstreams`/`certificates`/`settings`/`access_log` セクション、`match`/`action`/`pass`/`share`/`proxy`/`processes` 制御キー、`"key":` 全数のセンサス。 |
| `apmserver` | Elastic APM `apm-server.yml` — `apm-server:`/`output.*`/`queue:`/`logging:` blocks, output type count, toggles, list items. |
| `appdynamics` | AppDynamics `controller-info.xml` — root attributes, `<property name= value=/>` extensions, `<application>`/`<tier>`/`<node>` containers, identity keys. |
| `datadog` | Datadog Agent `datadog.yaml` — top keys (`api_key`/`site`/`dd_url`), `*_config:` sections, `*_enabled` toggles, `listeners:`/`config_providers:` items. |
| `instana` | Instana `configuration.yaml`/`agent.properties` — `com.instana.plugin.<name>:` plugin sections, `key:`/`key=` settings, `secrets` lists. |
| `newrelic` | New Relic `newrelic.yml`/`newrelic-infra.yml` — `common:`/`production:` env sections, `transaction_tracer`/`distributed_tracing`/`application_logging` feature blocks. |
| `pinpoint` | Pinpoint `pinpoint.config` — `profiler.*` dotted properties grouped by second-level prefix, `*.enabled` plugin toggles. |
| `skywalking` | SkyWalking `agent.config` — `agent.*`/`collector.*`/`plugin.*`/`profile.*` dotted groups, `key=value`/`key: value` lines. |
| `arduinoconf` | Arduino `arduino-cli.yaml`/`sketch.json`/`library.properties` — `board_manager`/`directories`/`updater` sections, `additional_urls`/`fqbn` board keys, `name=`/`architectures=`/`depends=` library props. |
| `defconfig` | Kernel/U-Boot/Buildroot `*_defconfig`/`*.config` fragments — `CONFIG_X=v`, `# CONFIG_X is not set`, `=y/n/m` values, kernel-family split. |
| `kconfig` | Kconfig language (Linux/Zephyr/Buildroot) — `config`/`menuconfig`/`menu`/`choice`/`if`/`source` blocks, `bool`/`tristate`/`default`/`depends on`/`select`/`range`/`help` attrs. |
| `mbedapp` | Mbed OS `mbed_app.json`/`mbed_lib.json` — `config`/`macros`/`target_overrides`/`requires` sections, `macro_name`/`value`/`help_text` param attrs, `*`/`TARGET_*` keys. |
| `platformio` | PlatformIO `platformio.ini` — `[env:*]`/`[platformio]`/`[common]`/`[user]` sections, `key = value` assigns, indented continuations, `board`/`platform`/`framework`/`lib_deps` option keys. |
| `sdkconfig` | ESP-IDF `sdkconfig` — `CONFIG_X=y/n/m/"…"/number`, `# CONFIG_X is not set`, `CONFIG_<FAMILY>_` family dedup, header banner. |
| `westconf` | Zephyr `west.yml` west manifest — `manifest:`/`defaults:`/`remotes:`(`- name:`/`url-base:`)/`projects:`(`- name:`/`remote:`/`repo-path:`/`import:`)/`self:` scopes. |
| `logindefs` | `/etc/login.defs` — `KEY VALUE` whitespace settings, `MAIL`/`PASS`/`UID`/`SYS_*`/`GID`/`ENCRYPT`/`SHA_CRYPT`/`UMASK`/`USERGROUPS`/`CREATE`/`LOGIN` family dedup, `yes`/`no`/path/number value split. |
| `modprobeconf` | `modprobe.d/*.conf`/`modprobe.conf` — `alias`/`options`(per-line `k=v` count)/`blacklist`/`install`/`remove`/`softdep`/`use`/`include`/`depmod`/`prune`/`forbid` directives, `\` continuations. |
| `networkd` | systemd-networkd `.network`/`.netdev`/`.link` — `[Match]`/`[Link]`/`[Network]`/`[Address]`/`[Route]`/`[DHCPv4]`/`[NetDev]`/`[VLAN]`/`[WireGuard]` sections, match/route key scope split, CIDR value count. |
| `pamstack` | PAM `/etc/pam.conf`/`/etc/pam.d/*` — `type control module-path args` lines, `required`/`requisite`/`sufficient`/`optional` vs `[value=action]` controls, `include`/`substack`/`@include`, `pam_*.so` modules, `-`/`!` flags. |
| `sysctlconf` | `sysctl.conf`/`sysctl.d/*.conf` — `key = value` assigns, dotted top-group dedup, `*`/`[]` wildcards, numeric/`0`/`1` value split. |
| `tmpfilesd` | systemd `tmpfiles.d/*.conf` — type chars `d D e v q Q f F w W L C p m c b z Z t T h H a A r R x X`, `!+-=~` modifier prefix strip, mode/age/arg column buckets. |
| `udevrules` | udev `.rules` — `KEY op "value"` comma-split pairs, `==`/`!=` match vs `=`/`:=`/`+=`/`-=` assign ops, `ATTR{}`/`ATTRS{}`/`ENV{}`/`SYSCTL{}`/`TEST{}`/`IMPORT{}` refs, `RUN`/`PROGRAM`/`GOTO`/`LABEL`/`IMPORT` flow keys. |
| `archinstall` | archinstall `config.json`/`user_configuration.json` — `archinstall-language`/`disk_config`/`locale_config`/`mirror_config`/`network_config`/`profile_config`/`audio_config`/`kernels`/`packages`/`services`/`users`/`swap`/`ntp`/`parallel_downloads` known keys by value kind. |
| `autoyast` | SUSE AutoYaST `autoinst.xml` — `<profile …yast2ns>` root, top config sections, `config:type="list"`/`"boolean"`/`"integer"`/`"string"` typed elements, `<![CDATA[` script blocks. |
| `calamares` | Calamares `settings.conf`/`netinstall.yaml` — `sequence:` `- show:`/`- exec:` groups, per-module entries, `branding`/`prompt-install`/`dont-chroot`/`oem-setup`/`disable-cancel` top keys. |
| `debconf` | `debconf-set-selections` files — `<owner> <question> <type> <value>` 4-token entries, select/multiselect/boolean/seen type split, package-owner dedup. |
| `kickstart` | RHEL/Fedora Kickstart `.ks` — col-0 commands (`lang`/`part`/`volgroup`/`network`/`rootpw`…), `%packages`/`%pre`/`%post`/`%end`/`%addon` sections, `--opt=value` options, package/script bodies. |
| `preseed` | Debian `preseed.cfg` — `d-i <question> <type> <value>` entries, string/boolean/select/multiselect/seen type split, `d-i`/`anna`/`tasksel` owner dedup. |
| `pxelinux` | SYSLINUX/PXELINUX/ISOLINUX `pxelinux.cfg` — `LABEL` entries, `MENU` sub-directives, `KERNEL`/`LINUX`/`INITRD`/`BOOT`, `APPEND`/`IPAPPEND`/`SYSAPPEND`, `DEFAULT`/`PROMPT`/`TIMEOUT`/`ONTIMEOUT` globals. |
| `bitcoinconf` | Bitcoin Core `bitcoin.conf` — `key=value`+bare `key` flags, `[main]`/`[test]`/`[signet]`/`[regtest]` network sections, known options, `0`/`1` bools, repeatable `addnode`/`connect`/`zmqpub*`/`loadwallet`. |
| `cardanoconf` | Cardano node `config.json` — PascalCase top keys, `Trace*`/`TargetNumberOf*`, `*GenesisFile`/`*GenesisHash`, `EnableP2P`/`PeerSharing`/`defaultScribes`/`setupScribes`/`minSeverity`, value-kind split. |
| `gethconf` | go-ethereum `dumpconfig`/`config.toml` — PascalCase tables `[Eth]`/`[Node]`/`[Node.P2P]`/`[Eth.TxPool]`/…, CamelCase keys, bool/string/number/array values. |
| `lndconf` | Lightning `lnd.conf` — `[Application Options]`/`[Bitcoin]`/`[Btcd]`/`[Neutrino]`/`[watchtower]`/`[routerrpc]` sections, `chain.sub=key` dot-keys, `;`/`#` comments. |
| `monero` | Monero `monerod.conf` — kebab-key `key=value`, `p2p-*`/`rpc-*`/`log-*`/`zmq-*`/`limit-*`/`bg-*`/`bootstrap-*` group dedup, port/endpoint values. |
| `parityconf` | Parity/OpenEthereum `config.toml` — `[parity]`/`[network]`/`[rpc]`/`[mining]`/`[footprint]`/`[snapshots]`/`[dapps]`/`[secretstore]` sections, snake_case keys, bool/string/number/list values. |
| `suiconf` | Sui `fullnode.yaml`/validator config — kebab-case top keys (`db-path`, `network-address`, `json-rpc-address`, `genesis`, `p2p-config`, `authority-store-pruning-config`, `checkpoint-executor-config`, …), nested maps, flow values. |
| `dolphinconf` | Dolphin `Dolphin.ini`/`GFX.ini`/`WiimoteNew.ini` — `[General]`/`[Core]`/`[Interface]`/`[Display]`/`[DSP]`/`[Controls]`/`[Video]`/`[Wiimote*]` sections, `Key = True/False` values. |
| `mameconf` | MAME `mame.ini`/`ui.ini` — whitespace `key value` (no `=`), `*path`/`*_directory` groups, video/screen/input/debug option names, `0`/`1` toggles. |
| `pcsx2conf` | PCSX2 `PCSX2_ui.ini`/`PCSX2_vm.ini` — `[EmuCore]`/`[EmuCore/Speedhacks]`/`[EmuCore/CPU/Recompiler]`/`[GSWindow]`/`[Filenames]` path-style sections, `enabled`/`disabled` values, `Enable*`/`Disable*` toggles. |
| `ppssppconf` | PPSSPP `ppsspp.ini`/`controls.ini` — `[General]`/`[CPU]`/`[Graphics]`/`[Sound]`/`[SystemParam]`/`[Network]`/`[Achievements]` sections, `Key = True/False` values. |
| `retroarch` | RetroArch `retroarch.cfg` — `key = "quoted"`/`key = value` lines, `video_*`/`audio_*`/`input_*`/`menu_*`/`savestate_*`/`rewind_*`/`libretro_*`/`netplay_*` prefix groups. |
| `rpcs3conf` | RPCS3 `config.yml` — `Core:`/`VFS:`/`Video:`/`Audio:`/`Input/Output:`/`System:`/`Net:`/`Miscellaneous:`/`Log:`/`Debug:` top sections, space-containing subkeys, `Enabled`/`Disabled` values. |
| `yuzuconf` | yuzu/sudachi `qt-config.ini` — `[General]`/`[UI]`/`[Shortcuts]`/`[Core]`/`[Graphics]`/`[Controls]`/`[Data%20Storage]` sections, Qt `Parent\Child=key` backslash keys, `%20` escapes. |
| `curaconf` | Ultimaker Cura `*.inst.cfg`/`cura.cfg` — `[general]`/`[metadata]`/`[values]`/`[machine]`/`[containers]` sections, required `setting_version` metadata, per-section entry tracking. |
| `klipperconf` | Klipper `printer.cfg` — `[stepper x]`/`[gcode_macro NAME]`/`[tmc2209 …]` space-named sections, `key: value` pairs, `PA0`/`!PC1`/`gpio` pin aliases, driver/macro section families. |
| `marlinconf` | Marlin `Configuration.h`/`Configuration_adv.h` — `#define`/`//#define` enabled vs disabled options, `_ENDSTOP_INVERTING`/`_DRIVER_TYPE`/`TEMP_SENSOR_*`/`USE_*_PLUG` families, flag/numeric/string values. |
| `moonrakerconf` | Moonraker `moonraker.conf` — `[server]`/`[authorization]`/`[update_manager …]`/`[power device]` component sections, `key: value` pairs, device-name second-words. |
| `octoprint` | OctoPrint `config.yaml` — `server`/`webcam`/`appearance`/`accessControl`/`serial`/`plugins` top keys, `plugins:` child plugin-id tracking. |
| `orcaslicer` | OrcaSlicer `*.ini` — `generated by OrcaSlicer` marker, `print_sequence`/`auto_calibrate`/`curr_bed_type`/`machine_pause_gcode` Orca-only keys vs shared slicer keys. |
| `prusaslicer` | PrusaSlicer `*.ini` — `[print]`/`[filament]`/`[printer]`/`[print:名前]` preset sections, `key = value`, `*gcode`/`*temperature*`/`inherits` families. |
| `aercconf` | aerc `aerc.conf`/`binds.conf`/`accounts.conf` — `[ui]`/`[viewer]`/`[composer]`/`[filters]`/`[triggers]`/`[statusline]`/`[templates]`/`[linter]` sections, `[ui:account=…]` context sections, `key=value`. |
| `fetchmailconf` | fetchmail `.fetchmailrc` — `poll`/`server`/`skip`/`defaults`/`set` heads, `proto`/`user`/`password`/`is`/`here`/`ssl` option words. |
| `mbsyncrc` | isync/mbsync `.mbsyncrc` — `IMAPAccount`/`IMAPStore`/`MaildirStore`/`Channel`/`Group` object blocks, `Host`/`User`/`PassCmd`/`SSLType`/`Far`/`Near`/`Patterns`/`SyncState` keys. |
| `msmtprc` | msmtp `.msmtprc` — `defaults`/`account name`/`account default :` blocks, `host`/`port`/`from`/`user`/`password`/`auth`/`tls*` keys, TLS/auth classification. |
| `muttrc` | Mutt `.muttrc` — `set`/`unset`/`bind`/`macro`/`color`/`*-hook`/`source`/`mailboxes`/`my_hdr` command heads. |
| `neomuttconf` | NeoMutt `.neomuttrc` — mutt syntax + `sidebar_*`/`nm_*`/`ts_*` vars, `virtual-mailboxes`/`named-mailboxes`/`lua` NeoMutt-only commands. |
| `offlineimap` | OfflineIMAP `.offlineimaprc` — `[general]`/`[Account name]`/`[Repository name]`/`[mbnames]`/`[ui.x]` sections, `localrepository`/`remoterepository`/`type`/`folderfilter`/`nametrans` keys. |
| `hexchat` | HexChat `hexchat.conf` — 平坦な `key = value` 群、`irc_*`/`gui_*`/`dcc_*`/`nick_*`/`completion_*` プレフィックス系。 |
| `irssi` | Irssi `~/.irssi/config` — `servers = (`/`settings = {` トップブロック + `key = value;` + `Name = { };` 辞書エントリ。 |
| `matterbridge` | Matterbridge `matterbridge.toml` — `[irc.x]`/`[discord.x]` 等プロトコルテーブル + `[[gateway]]`/`[[gateway.inout]]` 配列テーブル。 |
| `pidginconf` | Pidgin/libpurple `prefs.xml`/`accounts.xml` — `<purple>`/`<account>` ルート、`<pref>`/`<setting>`/`prpl-*` プロトコル。 |
| `unrealircd` | UnrealIRCd `unrealircd.conf` — `me`/`admin`/`class`/`oper`/`listen`/`link`/`allow`/`set` 等 `block { stmt; }` 形式、`include` 文。 |
| `weechat` | WeeChat `*.conf` — `[section]` + `key = value`、`server.name.*` ドット階層キー、`on`/`off` ブール。 |
| `znc` | ZNC `znc.conf` — `<Tag arg>`/`</Tag>` ブロック (属性なし位置引数) + `Key = Value`。 |
| `discourse` | Discourse `containers/app.yml` — `templates:`/`expose:`/`params:`/`env:`/`volumes:`/`hooks:` トップキー、`DISCOURSE_*`/`UNICORN_*`/`db_*` env。 |
| `ejabberd` | ejabberd `ejabberd.yml` — `hosts:`/`listen:`/`acl:`/`access_rules:`/`shaper_rules:`/`modules:` トップキー + `mod_*` モジュール項目。 |
| `mattermost` | Mattermost `config.json` — `"*Settings":` PascalCase セクション (~40)、`SiteURL`/`DriverName` 等 PascalCase キー。 |
| `ngircd` | ngIRCd `ngircd.conf` — `[Global]`/`[Limits]`/`[Options]`/`[SSL]`/`[Operator]`/`[Server]`/`[Channel]` セクション、`Key = Value`。 |
| `prosody` | Prosody `prosody.cfg.lua` — `key = value`/`key = { list; }` Lua 風代入、`VirtualHost "x"`/`Component "x" "type"` 宣言、`--` コメント。 |
| `synapse` | Matrix Synapse `homeserver.yaml` — `server_name:`/`listeners:`/`database:`/`modules:`/`macaroon_secret_key` 等 ~50 トップキー。 |
| `zulipconf` | Zulip `zulip.conf` — `[machine]`/`[postgresql]`/`[memcached]`/`[rabbitmq]`/`[application_server]`/`[sentry]` セクション。 |
| `gdmconf` | GDM `custom.conf`/`daemon.conf` — `[daemon]`/`[security]`/`[xdmcp]`/`[chooser]`/`[debug]` セクション、`AutomaticLogin*`/`WaylandEnable`/`DisallowTCP` 等。 |
| `lightdm` | LightDM `lightdm.conf` — `[LightDM]`/`[Seat:*]`/`[XDMCPServer]`/`[VNCServer]` セクション、`greeter-session`/`autologin-*`/`xserver-*` キー。 |
| `sddmconf` | SDDM `sddm.conf` — `[General]`/`[Theme]`/`[Users]`/`[Wayland]`/`[X11]`/`[Autologin]` セクション、`Numlock`/`Current`/`MinimumUid`/`VirtualTerminal` 等。 |
| `westonconf` | Weston `weston.ini` — `[core]`/`[shell]`/`[output]`/`[keyboard]`/`[terminal]`/`[launcher]` セクション、`keymap_*`/`panel-position`/`transform` キー。 |
| `xmodmap` | `.Xmodmap` — `keycode N = keysym…`/`keysym`/`pointer`/`clear`/`add`/`remove` 文の分類計数。 |
| `xorgconf` | X.Org `xorg.conf` — `Section`/`SubSection`/`EndSection` ブロック (~17 既知名)、`Identifier`/`Option`/`Driver` ステートメント。 |
| `xresources` | `.Xresources`/`Xdefaults`/`app-defaults` — `Name.Class*res: value` 行、`!` コメント、cpp `#define`/`#include`/`#if` ディレクティブ。 |
| `argusconf` | Argus `argus.conf`/`ra.conf`/`rarc` — `ARGUS_*`/`RA_*` 接頭辞 `KEY=value` 代入の分類計数。 |
| `arkimeconf` | Arkime/Moloch `config.ini` — `[default]`/`[cache]`/`[overrides.*]` セクション、`elasticsearch`/`pcapDir`/`passwordSecret`/`geoLite2*` キー。 |
| `pmacctconf` | pmacct `pmacctd.conf`/`nfacctd.conf`/`sfacctd.conf` — `key: value` コロン形式、`plugins`/`aggregate`/`nfacctd_*`/`sql_*`/`kafka_*`/`imt_*` キー。 |
| `suricata` | Suricata `suricata.yaml` — `%YAML 1.1` マーカ + `vars:`/`af-packet:`/`outputs:`/`app-layer:`/`detect-engine:` 等 ~50 既知トップキー。 |
| `wiresharkpref` | Wireshark `preferences`/`enabled_protos` — `pref.name: value` 行、`gui.`/`nameres.`/`tcp.`/`uat.`/`extcap.` 等 ~100 プロトコル接頭辞。 |
| `zeekctl` | ZeekControl `node.cfg`/`zeekctl.cfg` — `[manager]`/`[proxy-*]`/`[logger]`/`[worker-*]` セクション、`type`/`host`/`lb_method`/`pin_cpus`/`LogDir`/`SpoolDir` キー。 |
| `zeekscript` | Zeek `local.zeek`/`*.zeek`/`*.bro` — `@load`/`@ifdef`/`@load-sigs` ディレクティブ、`module`/`export`/`redef`/`event`/`hook` 宣言。 |
| `cephconf` | Ceph `ceph.conf` — `[global]`/`[mon]`/`[osd]`/`[mds]`/`[client]`/`[osd.0]` セクション、`fsid`/`mon_host`/`public_network`/`osd_journal` キー。 |
| `drbdconf` | DRBD `drbd.conf`/`*.res` — `global`/`common`/`resource`/`on <host>` ブロック、`device`/`disk`/`address`/`meta-disk`/`protocol` ステートメント。 |
| `glusterfs` | GlusterFS volfile (`*.vol`) — `volume`/`type`/`option`/`subvolumes`/`end-volume` 5構文。 |
| `hadoopconf` | Hadoop `*-site.xml` — `<property>`/`<name>`/`<value>`、`fs.defaultFS`/`dfs.*`/`mapreduce.*`/`yarn.*`/`hadoop.*`/`ha.zookeeper.*` 接頭辞。 |
| `lvmconf` | LVM `lvm.conf` — `devices {}`/`global {}`/`activation {}` 名前付きブロック、`filter`/`global_filter`/`use_devicesfile`/`udev_sync` キー。 |
| `nfsexports` | NFS `/etc/exports` — `/path host(opts)` エントリ、`rw`/`sync`/`root_squash`/`fsid`/`sec=` 等既知オプション。 |
| `samba` | Samba `smb.conf` — `[global]`/`[homes]`/`[printers]`/`[netlogon]`/`[sysvol]` セクション、`workgroup`/`security`/`vfs objects`/`valid users` キー。 |
| `contourconf` | Contour `contour.yml` — `profiles:`/`color_schemes:`/`word_delimiters`/`terminal_size`/`font` 既知トップキー。 |
| `footconf` | foot (Wayland) `foot.ini` — `[main]`/`[colors]`/`[cursor]`/`[key-bindings]`/`[tweak]` セクション、`font`/`term`/`alpha`/`regular0`/`blink` キー。 |
| `ghosttyconf` | Ghostty `config` — 平坦 `key = value`、`font-size`/`theme`/`window-padding-*`/`cursor-style`/`keybind` 等 ~80 キー。 |
| `itermdyn` | iTerm2 Dynamic Profiles JSON — `"Profiles"` 配列と `"Guid"`/`"Dynamic Profile"`/`"Custom Command"`/`"Ansi * Color"` PascalCase キー。 |
| `tabbyconf` | Tabby `config.yaml` — `hotkeys:`/`terminal:`/`profiles:`/`profileDefaults:`/`appearance:`/`ssh:` 既知トップキー。 |
| `weztermconf` | WezTerm `wezterm.lua` — `local wezterm = require`/`config.<opt> =`/`wezterm.<fn>(`/`return config`。 |
| `windowsterminal` | Windows Terminal `settings.json` — `profiles`/`schemes`/`actions`/`keybindings`/`themes` セクションと `guid`/`commandline`/`colorScheme` キー。 |
| `autofs` | autofs `auto.master`/`auto.*` — `<mount> <map> [opts]` エントリ、`file:`/`program:`/`yp:`/`ldap:`/`sss:` maptype、`-` オプション、`+map` 包含。 |
| `krb5conf` | MIT Kerberos `krb5.conf` — `[libdefaults]`/`[realms]`/`[domain_realm]`/`[kdc]`/`[logging]` セクション、`default_realm`/`kdc`/`admin_server`/`realm = {` ブロック。 |
| `nslcdconf` | nslcd (nss-pam-ldapd) `nslcd.conf` — 平坦 `key value`、`uid`/`gid`/`uri`/`base`/`binddn`/`tls_*`/`sasl_*`/`map`/`filter` キー。 |
| `rdpfile` | Windows `.rdp` — `name:type:value` (`s:`/`i:`/`b:`)、`full address`/`screen mode id`/`desktopwidth`/`audiomode`/`redirect*`/`gateway*` キー。 |
| `remminaconf` | Remmina `remmina.pref`/`*.remmina` — `[remmina]`/`[remmina_pref]` セクション、`name`/`protocol`/`server`/`colourdepth`/`ssh_*`/`gateway_*` キー。 |
| `sssdconf` | SSSD `sssd.conf` — `[sssd]`/`[nss]`/`[pam]`/`[domain/<名>]` セクション、`services`/`domains`/`id_provider`/`ldap_*`/`krb5_*`/`ad_*` キー。 |
| `xrdpconf` | xrdp `xrdp.ini`/`sesman.ini` — `[Globals]`/`[Logging]`/`[Channels]`/`[Xorg]`/`[Xvnc]`/`[X11rdp]`/`[SessionTypes]` セクション、`port`/`crypt_level`/`bitmap_cache`/`security_layer`/`param` キー。 |
| `auditdconf` | Linux auditd `auditd.conf` — `log_file`/`num_logs`/`flush`/`space_left_action`/`*_action` 既知キー + 値種別分類。 |
| `auditrule` | Linux audit `audit.rules` — `-w` watch/`-a` syscall/`-S`/`-F`/`-k` ルール + `-D`/`-b`/`-e`/`-f` 制御フラグ分類。 |
| `fail2ban` | Fail2ban `jail.conf`/`filter.d`/`action.d` — `[DEFAULT]`+jail セクション、`enabled`/`maxretry`/`bantime`/`failregex`/`action*` 既知キー。 |
| `journaldconf` | systemd-journald `journald.conf`/`journald.conf.d` — `[Journal]`/`[Upload]`、`Storage`/`SystemMaxUse`/`ForwardTo*`/`MaxLevel*` 既知キー。 |
| `logrotate` | logrotate `logrotate.conf`/`logrotate.d` — `path {` ブロック、`rotate`/`daily`/`size`/`prerotate`/`postrotate`/`endscript` ディレクティブ。 |
| `newsyslog` | BSD `newsyslog.conf` — `<file> [owner:group] <mode> <count> <size> <when> <flags>` 7欄、`Z`/`J`/`B`/`T` 圧縮フラグ。 |
| `rsyslogd` | rsyslog `rsyslog.conf`/`rsyslog.d` — レガシーセレクタ、`$ModLoad`/`$IncludeConfig` `$` ディレクティブ、`module(`/`template(`/`input(`/`action(`/`ruleset(` RAInerscript。 |
| `ferm` | ferm `ferm.conf`/`ferm.d` — `@def`/`@include`/`@hook` ディレクティブ、`domain`/`table`/`chain` ブロック、`policy`/ルール文を解析。 |
| `ipset` | `ipset save`/`ipset restore` 形式 — `create`/`add`/`del`/`destroy`/`swap`/`flush` コマンド、14 型・IPv6 判定・`timeout`/`comment`/`skbinfo` オプションを解析。 |
| `iptablessave` | `iptables-save`/`ip6tables-save` — `*<table>`・`:<chain> <policy>` 宣言・`-N`/`-A` ルール・`-j`/`-g` ジャンプ・`-m` マッチ・`COMMIT` を解析。 |
| `nftconf` | nftables `nftables.conf`/`nft -f` — `table <family>`・`chain`・`set`/`map`/`flowtable`/`counter`/`quota`・`type … hook`・`policy`・`elements`・verdict を解析。 |
| `pfconf` | OpenBSD `pf.conf` — `set`/`table`/`pass`/`block`/`nat`/`rdr`/`binat`/`match`/`queue`/`altq`/`anchor`/`antispoof`/`scrub`/`include` とマクロ・継続行を解析。 |
| `shorewall` | Shorewall `rules`/`zones`/`policy`/`interfaces`/`masq` — ~55 アクション分類 (ACCEPT/DROP/NAT/特殊)・ゾーン/ポリシー行を解析。 |
| `ufwrules` | UFW `user.rules`/`before.rules`/`after.rules` — `### tuple ###`/`### RULES ###`/`### LOGGING ###` マーカー・`-A ufw-*` チェーンルールを解析。 |
| `corosync` | Corosync `corosync.conf` — `totem`/`nodelist`/`node`/`logging`/`quorum` ブロック・`key: value`・ring アドレスを解析。 |
| `cibxml` | Pacemaker CIB XML — `<primitive>`/`<clone>`/`<rsc_location>`/`<rsc_colocation>`/`<rsc_order>`/`<nvpair>`/`<op>` 要素を解析。 |
| `crmconf` | crmsh スクリプト — `configure <文>`/`primitive`/`group`/`clone`/`location`/`colocation`/`order`/`property`/`op` を解析。 |
| `hacf` | Heartbeat `ha.cf` — `keepalive`/`deadtime`/`bcast`/`mcast`/`ucast`/`node`/`respawn`/`crm`/`stonith_host` 等既知キーを解析。 |
| `haresources` | Heartbeat `haresources` — `<node> <リソース…>` 行・`Agent::arg` 形式・IP/ストレージ/通知リソース分類を解析。 |
| `ldirectord` | ldirectord.cf (LVS) — `virtual=`/`real=`/`fallback=`/`service=`/`checktype=`/`scheduler=`/`emailalert=` 既知キーを解析。 |
| `clusterconf` | RHEL Cluster Suite `cluster.conf` XML — `<clusternode>`/`<fencedevice>`/`<failoverdomain>`/`<service>`/`<ip>`/`<fs>`/`<script>` 要素を解析。 |
| `log4j` | Apache Log4j 2 `log4j2.xml` census: `<Configuration` root, `<Console`/`<RollingFile`/`<Async` 等アペンダー、`<Logger>`/`<Root>`、レイアウト/フィルタ/ロールオーバーポリシー別計数。 |
| `log4perl` | `log4perl.conf` census: `log4perl.category.*`/`appender.* = Log::Log4perl::Appender::*`/`*.layout`/`filter.*`/`rootLogger`/`additivity` (log4j 互換プレフィックス対応)。 |
| `logback` | Logback `logback.xml`/`logback-spring.xml` census: `<appender class="ch.qos.logback.*">`、`<logger>`/`<root>`、`<encoder>`/`<pattern>`、rollingPolicy/fileNamePattern/maxHistory。 |
| `nlogconf` | NLog `NLog.config` census: `<nlog>`、`<target xsi:type="File|Console|AsyncWrapper|Database|…">`、`<logger name minlevel writeTo>` ルール、`<extensions>`/`<add>`、`<variable>`。 |
| `serilog` | Serilog `appsettings.json` `"Serilog"` セクション census: `Using`/`MinimumLevel`(Default/Override)/`WriteTo`/`Enrich`/`Properties`、Args 既知キー (path/rollingInterval/outputTemplate/…)。 |
| `winstonconf` | Winston `winston.createLogger({…})` census: `winston.transports.*`/`format.*`/`npm|syslog.levels`/level/silent/exitOnError/exceptionHandlers/defaultMeta。 |
| `zapconf` | Zap `zap.config`/`zap.yaml` census: `level`/`encoding`/`encoderConfig`(messageKey/levelKey/*Encoder)/`sampling`/`outputPaths`/`errorOutputPaths`。 |
| `alembic` | Alembic `alembic.ini` census: `[alembic]` (script_location/sqlalchemy.url/version_locations) + logging.configparser セクション (`[logger_*]`/`[handler_*]`/`[formatter_*]`) 分類。 |
| `flyway` | Flyway `flyway.conf` census: `flyway.<cat>.<key>` を接続/ロケーション/挙動/命名/プレースホルダ/出力/`flyway.<db>.*` ベンダ別に分類。 |
| `knexfile` | Knex `knexfile.js` census: `<env>: { client: '<dialect>', connection/pool/migrations/seeds/useNullAsDefault/searchPath }` キー種別集計。 |
| `liquibase` | Liquibase `liquibase.properties` census: `key: value`/`=`、changelog/DB 接続/出力/hub.*/parameter.*/`liquibase.command.*` 分類。 |
| `sequelizerc` | `.sequelizerc`/sequelize config census: `'config'`/`'*-path'` パス解決 + `development|test|production` × DB キー + `dialect` 値。 |
| `sqitchconf` | Sqitch `sqitch.conf` census: `[core]`/`[engine "pg"]`/`[target]`/`[deploy]` git-config 風セクション + dir/engine/user/var キー分類。 |
| `typeormconf` | TypeORM `data-source.ts`/`ormconfig.json`/`ormconfig.env` census: `TYPEORM_*` env・type/host/db キー・synchronize/entities/migrations/subscribers/cli 系。 |
| `dhcpcdconf` | dhcpcd `dhcpcd.conf` census: `interface`/`profile`/`static <opt>=<val>`/`option`/`nohook`/`slaac`/`duid` 等を scope/DHCP/IPv4-6/ルート/フラグ別に分類。 |
| `dhclientconf` | ISC `dhclient.conf` census: `request`/`require`/`send`/`option`/`supersede`/`prepend`/`interface`/`lease`/`timeout`/`retry` ステートメント分類。 |
| `hostapd` | hostapd `hostapd.conf` census: iface/radio/security(WPA/802.1X)/RADIUS/BSS/WPS/接頭辞系キー別計数。 |
| `iwdconf` | iwd `main.conf`・`<net>.psk`/`.8021x` census: `[General]`/`[Network]`/`[Scan]`/`[IPv4]`/`[Security]`/`[Settings]` セクション別計数。 |
| `nmconnection` | NetworkManager `.nmconnection` keyfile census: `[connection]`/`[ipv4]`/`[ipv6]`/`[wifi]`/`[wifi-security]`/`[802-1x]`/`[wireguard-peer.*]` 分類。 |
| `pppdconf` | pppd `options`/`pap-secrets`/`chap-secrets` census: 裸フラグ/`key value`/`key=value` + 4 欄 secrets + `no*`/`require-*`/`lcp-*`/`ipcp-*` 分類。 |
| `wpasupplicant` | wpa_supplicant `wpa_supplicant.conf` census: グローバル `key=value` + `network={}` ブロック内 ssid/psk/key_mgmt/eap/identity 等を分類。 |
| `chronyconf` | chrony `chrony.conf` census: `server`/`pool`/`peer`/`refclock` ソース + `allow`/`deny`/`local` + `driftfile`/`makestep`/`rtcsync`/`log*`/`keyfile`/`nts*`/`bindaddress` 分類、ソース内オプション別計数。 |
| `gpsd` | gpsd `/etc/default/gpsd` census: `KEY="value"` 形式、`DEVICES`/`GPSD_OPTIONS`/`USBAUTO`/`START_DAEMON`/`GPSD_SOCKET`/`GPSD_GROUP`/`GPSD_USER` 分類。 |
| `ntpconf` | ntpd `ntp.conf` census: `server`/`pool`/`peer`/`broadcast`/`restrict`/`keys`/`crypto`/`driftfile`/`statistics`/`filegen`/`logconfig`/`tos`/`tinker`/`enable`/`disable` 分類、ソース・restrict オプション別計数。 |
| `ntpsec` | NTPsec `ntp.conf`/`ntp.d` census: `refclock <driver>`/`nts`/`leapsmearinterval`/`mspps` 拡張 + クラシックディレクティブ、refclock オプション別計数。 |
| `openntpd` | OpenNTPD `ntpd.conf` census: `listen on`/`server`/`servers`/`pool`/`sensor`/`constraints from` 系、`weight`/`correction`/`refid`/`stratum`/`port` オプション別計数。 |
| `ptp4l` | linuxptp `ptp4l.cfg` census: `[global]`/`[eth*]`/`[unicast_master_table]` セクション + `domainNumber`/`priority*`/`clockClass`/`logSyncInterval`/`delay_mechanism`/`time_stamping`/`network_transport`/`pi_*` 分類。 |
| `timesyncd` | systemd-timesyncd `timesyncd.conf` census: `[Time]` セクション + `NTP`/`FallbackNTP`/`RootDistanceMaxSec`/`PollInterval{Min,Max}Sec`/`ConnectionRetrySec`/`SaveIntervalSec`/`SampleTimeoutSec` 分類。 |
| `grubconf` | GRUB2 `grub.cfg` census: `menuentry`/`submenu` + `set`/`linux`/`initrd`/`chainloader`/`insmod`/`search`/`terminal*` + `if`/`for`/`function` 構文分類。 |
| `grubenv` | GRUB `grubenv` 環境ブロック census: `saved_entry`/`boot_success`/`boot_indeterminate`/`kernelopts`/`menu_auto_hide`/`feature_*` 分類。 |
| `ipxescript` | iPXE `*.ipxe` スクリプト census: `#!ipxe` シバン + `:`ラベル + `dhcp`/`chain`/`kernel`/`initrd`/`boot`/`sanboot`/`img*` ネット・ブート命令 + `set`/`isset`/`iseq`/`goto`/`menu`/`item`/`choose`/`prompt` 変数・制御分類。 |
| `limine` | Limine `limine.cfg` census: `KEY=value` + `:`/`::` エントリ名行、`TIMEOUT`/`SERIAL`/`VERBOSE`/`THEME_*`/`INTERFACE_*` グローバルと `PROTOCOL`/`KERNEL_PATH`/`CMDLINE`/`MODULE_PATH` ブートキー分類。 |
| `refind` | rEFInd `refind.conf` census: `menuentry`/`submenuentry` ブロック + `scanfor`/`dont_scan_*`/`also_scan_*` スキャン制御 + `timeout`/`hideui`/`showtools`/`resolution`/`default_selection` グローバル分類。 |
| `systemdboot` | systemd-boot `loader.conf` + `entries/*.conf` (BLS Type #1) census: `title`/`version`/`sort-key`/`linux`/`efi`/`initrd`/`devicetree`/`options`/`default`/`timeout`/`auto-*` 分類。 |
| `ubootenv` | U-Boot 環境 (`fw_printenv`/`uEnv.txt`/`boot.scr`) census: `key=value` 代入 + `bootcmd`/`bootargs`/`ethaddr`/`loadaddr` 既知変数 + `setenv`/`run`/`tftpboot`/`bootm`/`if`/`for`/`mmc`/`sf`/`nand` コマンド分類。 |
| `eaglexml` | Autodesk EAGLE `.sch`/`.brd` XML。layer/part/signal/wire/pad/library 分類。 |
| `gedasch` | gEDA gschem `.sch`。`C`/`N`/`U`/`P`/`B`/`T`/`M`/`G` + `{}` 属性ブロック。 |
| `kicadpcb` | KiCad `.kicad_pcb` S式。footprint/pad/segment/via/zone/net/gr_* 分類。 |
| `kicadpro` | KiCad `.kicad_pro` JSON。board/schematic/libraries/meta キー分類。 |
| `kicadsch` | KiCad `.kicad_sch` S式。symbol/wire/bus/label/junction/property/pin 分類。 |
| `ltsconf` | LTspice `.asc`。SHEET/WIRE/SYMBOL/SYMATTR/FLAG/TEXT/RECTANGLE 分類。 |
| `spicenet` | SPICE ネットリスト。要素行/.subckt/.model/.tran/.param/継続行 分類。 |
| `ardour` | Ardour `.ardour` session XML — `Session` root census: `Route` tracks/buses, `Region`, `Playlist`, `Location` markers, `Plugin`, `Source` counts. |
| `audacity` | Audacity `.aup` project XML — `audacityproject` namespace check, `wavetrack`/`labeltrack`/`timetrack` tracks, `waveclip`, `sequence`, `waveblock`/`simpleblockfile` blocks, `label`, `import`. |
| `carla` | Carla `.carxp` patchbay XML — `CARLA-PRESET` root, `Plugin`/`Parameter`/`Cable`/`CustomData`/`Info` census. |
| `hydrogen` | Hydrogen `.h2song`/`.h2drumkit` XML — `pattern`/`instrument`/`note`/`layer`/`patternID`/`component` census. |
| `lmms` | LMMS `.mmp` project XML — `lmms-project` root, `track`/`note`/`pattern`/`bbtco`/`automationpattern`/`fxchannel` and instrument plugin census. |
| `mixxx` | Mixxx `mixxx.cfg` — INI-style `key value` sections classified into library/sound/control/broadcast/effect families. |
| `reaper` | REAPER `.rpp` project — `REAPER_PROJECT` header, `TRACK`/`ITEM`/`SOURCE` blocks, `VST`/`AU`/`JS`/`DX`/`LV2`/`CLAP` fx lines, `MARKER` census. |
| `codeclimate` | CodeClimate `.codeclimate.yml` | 検出・構造カウント |
| `codecov` | Codecov `codecov.yml` | 検出・構造カウント |
| `coveralls` | Coveralls `.coveralls.yml` | 検出・構造カウント |
| `dependabot` | Dependabot `dependabot.yml` | 検出・構造カウント |
| `mergify` | Mergify `.mergify.yml` | 検出・構造カウント |
| `releaseplease` | release-please `release-please-config.json` | 検出・構造カウント |
| `renovate` | Renovate `renovate.json` | 検出・構造カウント |
| `mapfile` | MapServer `.map` | 検出・構造カウント |
| `mapnikxml` | Mapnik XML | 検出・構造カウント |
| `mapproxyconf` | MapProxy `mapproxy.yaml` | 検出・構造カウント |
| `osm2pgsqlstyle` | osm2pgsql Lua スタイル | 検出・構造カウント |
| `planetilerconf` | Planetiler `config.yml` | 検出・構造カウント |
| `qgsproj` | QGIS プロジェクト `.qgs` | 検出・構造カウント |
| `tileservergl` | TileServer GL `config.json` | 検出・構造カウント |
| `aerospike` | Aerospike `aerospike.conf` | 検出・構造カウント |
| `dragonflyconf` | Dragonfly flagfile | 検出・構造カウント |
| `garnetconf` | Microsoft Garnet `.conf` | 検出・構造カウント |
| `keydbconf` | KeyDB `keydb.conf` | 検出・構造カウント |
| `memcachedconf` | memcached `-o` ファイル | 検出・構造カウント |
| `tarantool` | Tarantool `box.cfg` | 検出・構造カウント |
| `valkeyconf` | Valkey `valkey.conf` | 検出・構造カウント |
| `loki` | Loki `config.yaml` | 検出・構造カウント |
| `mimirconf` | Grafana Mimir `mimir.yaml` | 検出・構造カウント |
| `promtailconf` | Promtail `config.yaml` | 検出・構造カウント |
| `pyroconf` | Pyroscope `server.yaml` | 検出・構造カウント |
| `tempoconf` | Grafana Tempo `tempo.yaml` | 検出・構造カウント |
| `thanosconf` | Thanos bucket YAML | 検出・構造カウント |
| `vmagentconf` | VictoriaMetrics vmagent YAML | 検出・構造カウント |
| `bogofilter` | Bogofilter `bogofilter.cf` | 検出・構造カウント |
| `maildrop` | maildrop フィルタ | 検出・構造カウント |
| `newsboat` | newsboat `config` | 検出・構造カウント |
| `procmailrc` | procmail `.procmailrc` | 検出・構造カウント |
| `rss2email` | rss2email `config.cfg` | 検出・構造カウント |
| `sievescript` | Sieve スクリプト | 検出・構造カウント |
| `slrnconf` | slrn `.slrnrc` | 検出・構造カウント |
| `avaconf` | AVA `ava.config.js` / `"ava"` ブロック | 検出・構造カウント |
| `cypressconf` | Cypress `cypress.config.*` / `cypress.json` | 検出・構造カウント |
| `karmaconf` | Karma `karma.conf.js` | 検出・構造カウント |
| `mocharc` | Mocha `.mocharc.*` / `mocha.opts` | 検出・構造カウント |
| `playwrightconf` | Playwright `playwright.config.*` | 検出・構造カウント |
| `taprc` | node-tap `.taprc` / `tap.yml` | 検出・構造カウント |
| `vitestconf` | Vitest `vitest.config.*` / `test:` ブロック | 検出・構造カウント |
| `amfile` | automake `Makefile.am` | 検出・構造カウント |
| `configureac` | autoconf `configure.ac` | 検出・構造カウント |
| `premakeconf` | Premake `premake5.lua` | 検出・構造カウント |
| `qmakepro` | qmake `.pro` / `.pri` | 検出・構造カウント |
| `sconstruct` | SCons `SConstruct` / `SConscript` | 検出・構造カウント |
| `wafconf` | waf `wscript` | 検出・構造カウント |
| `xmakeconf` | xmake `xmake.lua` | 検出・構造カウント |
| `acemode` | Ace `mode-*.js` | 検出・構造カウント |
| `gtksrclang` | GtkSourceView `.lang` | 検出・構造カウント |
| `katesyntax` | Kate highlighting `.xml` | 検出・構造カウント |
| `textmategram` | TextMate `.tmLanguage` / `.json` | 検出・構造カウント |
| `treesittergram` | tree-sitter `grammar.js` | 検出・構造カウント |
| `vimsyntax` | Vim `syntax/*.vim` | 検出・構造カウント |
| `wordfileuew` | UltraEdit `.uew` wordfile | 検出・構造カウント |
| `airbyteconf` | Airbyte connector 設定 | 検出・構造カウント |
| `fivetranconf` | Fivetran connector 設定 | 検出・構造カウント |
| `hopconf` | Apache Hop pipeline/workflow | 検出・構造カウント |
| `ketl` | Pentaho Kettle `.ktr` | 検出・構造カウント |
| `meltano` | `meltano.yml` | 検出・構造カウント |
| `nififlow` | NiFi template/flow XML | 検出・構造カウント |
| `singerconf` | Singer tap config/catalog | 検出・構造カウント |
| `activemq` | `activemq.xml` | 検出・構造カウント |
| `hivemq` | `config.xml` (HiveMQ) | 検出・構造カウント |
| `ibmmq` | `qm.ini`/`mqs.ini` | 検出・構造カウント |
| `kubemq` | `kubemq.yaml` | 検出・構造カウント |
| `nsqconf` | `nsqd.cfg` | 検出・構造カウント |
| `rocketmq` | `broker.conf` | 検出・構造カウント |
| `vernemq` | `vernemq.conf` | 検出・構造カウント |
| `clashconf` | Clash `config.yaml` | 検出・構造カウント |
| `headscaleconf` | Headscale `config.yaml` | 検出・構造カウント |
| `nebulaconf` | Nebula `config.yml` | 検出・構造カウント |
| `shadowsocksconf` | Shadowsocks `config.json` | 検出・構造カウント |
| `singboxconf` | sing-box `config.json` | 検出・構造カウント |
| `tincconf` | tinc `tinc.conf` | 検出・構造カウント |
| `xrayconf` | Xray `config.json` | 検出・構造カウント |
| `chromaconf` | Chroma env `chroma_*` | 検出・構造カウント |
| `milvusconf` | Milvus `milvus.yaml` | 検出・構造カウント |
| `opensearch` | OpenSearch `opensearch.yml` | 検出・構造カウント |
| `qdrantconf` | Qdrant `config.yaml` | 検出・構造カウント |
| `soniccfg` | Sonic `config.cfg` | 検出・構造カウント |
| `vespaconf` | Vespa `services.xml` | 検出・構造カウント |
| `weaviateconf` | Weaviate env vars | 検出・構造カウント |
| `chasquidconf` | chasquid `chasquid.conf` | 検出・構造カウント |
| `harakaconf` | Haraka `config/*.ini`/`plugins` | 検出・構造カウント |
| `maddyconf` | maddy `maddy.conf` | 検出・構造カウント |
| `postalconf` | Postal `postal.yml` | 検出・構造カウント |
| `rspamdconf` | Rspamd UCL `*.conf` | 検出・構造カウント |
| `stalwartconf` | Stalwart `config.toml` | 検出・構造カウント |
| `zonemtaconf` | ZoneMTA `zonemta.toml` | 検出・構造カウント |
| `banditconf` | Bandit `.bandit` | 検出・構造カウント |
| `blackconf` | Black `[tool.black]` | 検出・構造カウント |
| `flake8conf` | flake8 `.flake8`/`[flake8]` | 検出・構造カウント |
| `isortconf` | isort `.isort.cfg`/`[isort]` | 検出・構造カウント |
| `mypyconf` | mypy `mypy.ini` | 検出・構造カウント |
| `pyrightconf` | Pyright `pyrightconfig.json` | 検出・構造カウント |
| `ruffconf` | Ruff `ruff.toml`/`[tool.ruff]` | 検出・構造カウント |
| `asoundrc` | ALSA `.asoundrc` / `asound.conf` | 検出・構造カウント |
| `defaultpa` | PulseAudio `default.pa` | 検出・構造カウント |
| `easyeffects` | EasyEffects preset `.json` | 検出・構造カウント |
| `jackrc` | JACK `.jackdrc` | 検出・構造カウント |
| `pipewireconf` | PipeWire `*.conf` (SPA-JSON) | 検出・構造カウント |
| `pulseclientconf` | PulseAudio `client.conf` / `daemon.conf` | 検出・構造カウント |
| `wireplumberconf` | WirePlumber `wireplumber.conf` | 検出・構造カウント |
| `cocosproj` | Cocos Creator プロジェクト設定 | 検出・構造カウント |
| `defoldproj` | `game.project` (Defold) | 検出・構造カウント |
| `gbstudio` | GB Studio `.gbsproj` | 検出・構造カウント |
| `loveconf` | LÖVE `conf.lua` | 検出・構造カウント |
| `rpgmakerconf` | RPG Maker `Game.ini`/`System.json` | 検出・構造カウント |
| `unitymanifest` | Unity `manifest.json` | 検出・構造カウント |
| `unitysettings` | Unity `ProjectSettings.asset` | 検出・構造カウント |
| `aideconf` | `aide.conf` | 検出・構造カウント |
| `falcoconf` | `falco.yaml` | 検出・構造カウント |
| `lynisconf` | `custom.prf` (Lynis) | 検出・構造カウント |
| `osqueryconf` | `osquery.conf` | 検出・構造カウント |
| `ossecconf` | `ossec.conf` (Wazuh) | 検出・構造カウント |
| `rkhunter` | `rkhunter.conf` | 検出・構造カウント |
| `sysmonconf` | Sysmon XML | 検出・構造カウント |
| `alexrc` | `.alexrc` | 検出・構造カウント |
| `codespell` | `.codespellrc` | 検出・構造カウント |
| `cspell` | `cspell.json` | 検出・構造カウント |
| `proselint` | `.proselintrc` | 検出・構造カウント |
| `redpen` | `redpen-conf.xml` | 検出・構造カウント |
| `textlint` | `.textlintrc` | 検出・構造カウント |
| `vale` | `.vale.ini` | 検出・構造カウント |
| `earthly` | `Earthfile` | 検出・構造カウント |
| `justfile` | `Justfile` | 検出・構造カウント |
| `leiningen` | `project.clj` | 検出・構造カウント |
| `mixexs` | `mix.exs` | 検出・構造カウント |
| `rakefile` | `Rakefile` | 検出・構造カウント |
| `rebarconfig` | `rebar.config` | 検出・構造カウント |
| `taskfile` | `Taskfile.yml` | 検出・構造カウント |
| `appcache` | `CACHE MANIFEST` | 検出・構造カウント |
| `browserconfig` | `browserconfig.xml` | 検出・構造カウント |
| `extmanifest` | 拡張機能 `manifest.json` MV2/MV3 | 検出・構造カウント |
| `usercss` | `==UserStyle==` メタブロック | 検出・構造カウント |
| `userscript` | `==UserScript==` メタブロック | 検出・構造カウント |
| `webmanifest` | `site.webmanifest` | 検出・構造カウント |
| `widgetxml` | W3C widget `config.xml` | 検出・構造カウント |
| `appveyor` | `appveyor.yml` | 検出・構造カウント |
| `buildkite` | `pipeline.yml` | 検出・構造カウント |
| `cirrus` | `.cirrus.yml` | 検出・構造カウント |
| `giteaaction` | `.gitea/workflows` | 検出・構造カウント |
| `harness` | `pipeline.yaml` | 検出・構造カウント |
| `travisci` | `.travis.yml` | 検出・構造カウント |
| `woodpecker` | `.woodpecker.yml` | 検出・構造カウント |
| `bundlerconf` | `.bundle/config` | 検出・構造カウント |
| `cargoconf` | `.cargo/config.toml` | 検出・構造カウント |
| `gemrc` | `.gemrc` | 検出・構造カウント |
| `mvnsettings` | `.m2/settings.xml` | 検出・構造カウント |
| `npmrc` | `.npmrc` | 検出・構造カウント |
| `nugetconfig` | `nuget.config` | 検出・構造カウント |
| `pypirc` | `.pypirc` | 検出・構造カウント |
| `actionlint` | `.github/actionlint.yaml` | 検出・構造カウント |
| `hadolintconf` | `.hadolint.yaml` | 検出・構造カウント |
| `markdownlint` | `.markdownlint.json` | 検出・構造カウント |
| `reviveconf` | `revive.toml` | 検出・構造カウント |
| `shellcheckrc` | `.shellcheckrc` | 検出・構造カウント |
| `staticcheckconf` | `staticcheck.conf` | 検出・構造カウント |
| `yamllint` | `.yamllint` | 検出・構造カウント |
| `cgitrc` | cgit `cgitrc` | 検出・構造カウント |
| `giteaapp` | Gitea `app.ini` | 検出・構造カウント |
| `gitlabrb` | GitLab omnibus `gitlab.rb` | 検出・構造カウント |
| `gitwebconf` | gitweb `gitweb_config.perl` | 検出・構造カウント |
| `gogsconf` | Gogs `app.ini` | 検出・構造カウント |
| `phabricatorconf` | Phabricator `local.json` | 検出・構造カウント |
| `srhtconf` | sourcehut `config.ini` | 検出・構造カウント |
| `hexgrid` | Axial-coordinate hex math (`Hex`, `DIRECTIONS`, `distance`, `line`, `ring`, `spiral`, odd/even-r offset conversion, `random_in_range`, `hex_astar` shortest paths) — the redblobgames recipe set, integer-exact and `DetHash`-pinned. |
| `terminal` / `camera` | Headless cell buffer with 24-bit ANSI output, diffing, and a world→screen camera. |
| `turn` / `combat` / `inventory` / `status` / `random_table` / `dice` | Energy scheduler, integer combat, items, buff/debuff timers, weighted loot/spawn tables, `NdM±K` dice notation. |
| `damage` / `encounter` / `affix` / `equipment` | Typed damage + resistance profiles, procedural group encounters, item enchantment, worn loadouts with stat aggregation. |
| `equipment` / `progression` / `lightmap` / `faction` | Worn-item loadout per body slot with cursed/locked-item support, XP/level curves, ambient illumination grid, inter-faction reputation. |
| `meta` | Cross-run meta-progression: permanent unlock flags and all-time best records that survive permadeath (`MetaProgress`). |
| `identify` | Scrambled per-seed item appearances (unidentified potions/scrolls) revealed on demand (`Identification`). |
| `threat` / `pool` / `tween` / `wallet` / `shop` / `dialogue` / `trigger` | Per-combatant aggro tables, bounded regenerating resources (mana/stamina), eased time-driven value interpolation (`Tween`) plus single-clock chained playback (`TweenSequence`), fungible currency wallets, wallet-backed buy/sell price listings, branching NPC conversation trees, condition→action rule sets for scripted events. |
| `savefile` | Versioned, checksummed binary save framing. |
| `bits` | LSB-first bit-level wire codec (`BitWriter`/`BitReader`): packed bitfields, ranged integers, canonical varint+zigzag — the lockstep packet primitive. |
| `noise` | Deterministic integer value-noise and hashing for procedural generation — value/fbm/ridge/turbulence plus Worley cellular noise (exact F1/F2). |

## Runnable examples

20+ self-contained demos render to the terminal via the `terminal` module
(24-bit ANSI, zero OS dependencies — they run unchanged in CI):

```text
cargo run --example roguelike_demo          # mapgen + A* + FOV + scheduler + combat
cargo run --example wfc_demo                 # Wave Function Collapse biome generation
cargo run --example noise_terrain_demo       # 3-octave FBM terrain + biome heat-map
cargo run --example influence_demo           # influence-map heat-map + HUD panel + steering
cargo run --example content_pipeline_demo    # parse → validate → load → render, with diagnostics
cargo run --example replay_demo              # desync detection + rollback (exits non-zero on failure)
cargo run --example savefile_demo            # save framing: round-trip, corruption, versioning
cargo run --example status_effects_demo      # StatusSet + Inventory + Scheduler + combat
cargo run --example ai_behavior_demo         # FSM + SpatialHash + Cooldown + TimerQueue
cargo run --example menu_textlayout_demo     # Menu navigation + word-wrap + text layout helpers
cargo run --example camera_viewport_demo     # Camera viewport + TileMap + ChangeTracker + Profiler
cargo run --example geometry_easing_demo     # line / line_of_sight / Aabb / Fixed easing sparklines
cargo run --example input_pipeline_demo      # KeyMap / InputBuffer / CmdQueue deterministic input
cargo run --example autotile_demo            # bitmask auto-tiling: compute_all + SimpleTileTable
cargo run --example relations_demo           # entity parent/child forest + cycle guard
cargo run --example multimap_demo            # multi-floor dungeon stack + stair connectors
cargo run --example archetype_demo           # ArchTable ECS: dense iteration + O(1) migration
cargo run --example asset_store_demo         # AssetStore<T> generational handle safety
cargo run --example hud_panels_demo          # HudPanel + BarWidget + StatLine status screen
cargo run --example timestep_demo            # FixedTimestep accumulator + death-spiral guard
cargo run --example cave_spawn_demo          # cellular cave + depth-scaled RandomTable + Distance
cargo run --example neural_softbody_demo      # fixed-point tactile neural surrogate soft-body obstacle/rail replay
cargo run --example neural_safetensors_demo   # SafeTensors policy quantization + replay equality
cargo run --example neural_evolution_demo     # seeded integer-only neural surrogate soft-body policy evolution
cargo run --example scatter_pipeline_demo    # poisson_disc → voronoi → MST → BitWriter
```

Pipe any of them to a truecolor terminal for full colour; in a plain pipe the
ANSI bytes still flow to stdout and the summary line prints to stderr.

## The content pipeline

```text
text --[parser]--> Content --[validator]--> --[loader]--> ECS world
            ^                                   |
            +-------------[serializer]----------+
```

Author game elements as plain text, validate them, and load them into a live
world. The round-trip `parse(serialize(c)) == c` is property-tested over
thousands of generated bundles.

### `.game` format

```text
prefab <name> [extends <base>]
  glyph <char>
  color <#RRGGBB>
  stat  <key> <int>
  flag  <name>
tile  <name> <glyph> <#RRGGBB>
level <name> <W>x<H>
  row   <cells>
  spawn <prefab> <x> <y>
```

`extends` makes a prefab a field-level patch of its base: `stat` keys and
`flag`s are merged (the child wins a shared stat key), while `glyph`/`color`
override only where the child writes the line itself. Bases can extend bases;
missing bases and cycles are validation errors. `gamec --fmt` keeps the
overlay — it never flattens a child into its resolved form.

## The `gamec` tool

```text
gamec <file.game>          # validate; non-zero exit on error (CI content gate)
gamec --fmt <file.game>    # validate and emit canonical text to stdout
gamec --check <file.game>  # validate formatting only, no output (like `cargo fmt --check`)
gamec --json <file.game>   # emit all diagnostics as machine-readable JSON to stdout
gamec --sarif <file.game>  # emit diagnostics as SARIF 2.1.0, for GitHub Code Scanning
gamec --verify <file.game> # audit bundle determinism; non-zero exit on divergence
```

### The determinism gate

`gamec --verify` is the SyncTest as a standard command. For every level in
the bundle it loads the level twice from scratch, runs a canonical seeded
soak over the loaded world, and checks the run three ways: the two loads
must hash identically, two identical runs must produce identical per-tick
hash traces, and rolling back to resimulate at every frame must reproduce
the straight-through run. Divergence is reported with the **first
diverging tick** and both hashes — a report, never a panic. The exit code
is the contract: `0` when every level is deterministic, `1` on validation
errors or divergence, `2` on usage errors or unreadable input.

Run it on every commit so a nondeterministic change fails the build the
day it lands, not the day a replay desyncs:

```yaml
# .github/workflows/determinism.yml — in *your* repository, against your game
name: determinism
on: [push, pull_request]
jobs:
  verify-content:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - name: Build gamec
        run: cargo build --release --bin gamec
      - name: Content gate (well-formed and self-consistent)
        run: ./target/release/gamec content/game.game
      - name: Determinism gate (loads and replays reproduce bit-for-bit)
        run: ./target/release/gamec --verify content/game.game
```

The same check is available as a library call —
`izanagi_kit::bundle_verify::verify_bundle` — for embedding in your own
test suite, where the report's `final_hash` can be pinned as a regression
value. What it does not check: that the content is *good*. The soak is a
reference workload over the loaded world, not your game's simulation;
audit that with `izanagi_kit::sim::audit`.

Diagnostics are rustc/clang-style, with the offending source line and a caret:

```text
dungeon.game:2:9: error: glyph must be one character
  glyph @@
        ^
```

### The generate → verify → repair loop

When content is machine-authored — procedural templates or an LLM — this
pipeline is the gate that output must pass before it reaches the sim:

```text
generate text → gamec --json (or --sarif) → feed diagnostics back → repeat
```

The diagnostics are designed for the mistakes machine authors actually make:
references to prefabs that were renamed or never defined, spawn coordinates
outside the level, duplicate names, glyphs that cannot render. `--json` /
`--sarif` exist so the verifier is itself machine-readable — a generator can
consume them and retry without a human parsing prose.

What it does not check: that the content is *good*. "Well-formed and
self-consistent" is the contract; balance and intent remain the author's.

## Build and test

```text
cargo test          # all unit + integration tests
cargo run --bin gamec -- examples/dungeon.game
cargo run --example roguelike_demo            # see "Runnable examples" above
```

## Development

The whole verification gate is one command, run from the **repository root**:

```text
tools/gate.sh
```

It runs fmt, the workspace tests, clippy and rustdoc at zero warnings, the
pinned determinism hashes, the `kit_bridge` integration hash, the
self-asserting pipeline demo, and `cargo package` for both crates. Enable the
git hooks (fast checks on commit, the full gate on push) from the repository
root:

```text
git config core.hooksPath .githooks
```

CI is **not yet enabled** on the hosted repository — the agent sessions that
develop this branch cannot push workflow files. The ready-to-install
definition lives at [`../docs/ci/ci.yml`](../docs/ci/ci.yml), with
instructions in [`../docs/ci/README.md`](../docs/ci/README.md); its main job
runs the same `tools/gate.sh`, so local green and CI green mean the same
thing.

## Determinism notes

- Gameplay math uses `fixed::Fixed`, not floats, so results are reproducible
  across CPUs and compilers.
- Randomness flows through one seeded `SplitMix64` stream advanced in a fixed
  order; never seed from the wall clock in code that must replay.
- `timestep` uses integer nanoseconds, introducing no nondeterminism.
- Fold `world_hash` over canonical (sorted) state each frame and assert the
  sequence in CI to catch divergence.

## Project documents

- [`SPEC.md`](./SPEC.md) — module contracts and invariants.
- [`GAME_DEV_TAXONOMY.md`](./GAME_DEV_TAXONOMY.md) — capability map with
  per-feature implementation status, organized by game-dev discipline.
- [`RESEARCH.md`](./RESEARCH.md) — category-by-category survey of external
  prior art (arXiv papers, comparable OSS), with what was implemented (and
  the commit) or deliberately deferred (and why).
- [`CHANGELOG.md`](./CHANGELOG.md) — release history.

(Superseded audit documents were deleted rather than left to mislead; they
remain in git history, and the facts they tracked are now build-checked —
see `tests/docs_are_current.rs`.)

## License

Dual-licensed under either of [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE) at your option.
