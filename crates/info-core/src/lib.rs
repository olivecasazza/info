//! Renderer-agnostic content for the info site.
//!
//! This is the single source of truth ported verbatim from the Nuxt
//! components (`ProjectsWrapper.vue`, `ExperienceList.vue`). Every renderer —
//! the Dioxus web panels, the ratatui terminal, the ratzilla browser terminal
//! — reads this same data, so the *content* stays identical across skins while
//! the *layout* moves into a panel workspace.
//!
//! It is intentionally `#![no_std]`-friendly in spirit: pure `&'static` const
//! data, no dependencies, no platform APIs, so it compiles cleanly to both
//! `wasm32-unknown-unknown` and the native host target.

#![forbid(unsafe_code)]

/// An external link shown under a project (`↳ label`).
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// Short label, e.g. `"source"`, `"demo"`, `"Hydra"`.
    pub label: &'static str,
    /// Destination URL.
    pub url: &'static str,
}

/// One project / library / notebook entry.
#[derive(Clone, Copy, Debug)]
pub struct Project {
    /// Display heading, e.g. `"bird-nix"`.
    pub heading: &'static str,
    /// One-line description.
    pub text: &'static str,
    /// In-site route to the detail page, e.g. `"/lib/bird-nix"`.
    pub link: &'static str,
    /// External links rendered as a row beneath the description.
    pub links: &'static [Link],
    /// Dated milestones, oldest first; the first opens the project's branch.
    pub milestones: &'static [Milestone],
    /// Still in development: its branch stays open to the present instead of
    /// merging back at the last milestone.
    pub active: bool,
}

/// A titled group of [`Project`]s (`libraries`, `projects`, `notebooks`).
#[derive(Clone, Copy, Debug)]
pub struct Category {
    /// Group title.
    pub subject: &'static str,
    /// Entries in the group, in display order.
    pub items: &'static [Project],
}

/// A UTC calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    /// Year, e.g. `2026`.
    pub year: u16,
    /// Month, `1..=12`.
    pub month: u8,
    /// Day of the month, `1..=31`.
    pub day: u8,
}

const fn date(year: u16, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

/// What a [`Milestone`] marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MilestoneKind {
    /// The work began.
    Start,
    /// A notable change.
    Change,
    /// A tagged release.
    Release,
}

/// One dated event in a project's history.
#[derive(Clone, Copy, Debug)]
pub struct Milestone {
    /// When it happened.
    pub date: Date,
    /// What it marks.
    pub kind: MilestoneKind,
    /// One-line caption.
    pub text: &'static str,
}

const fn milestone(date: Date, kind: MilestoneKind, text: &'static str) -> Milestone {
    Milestone { date, kind, text }
}

/// One position held at a [`Experience`] company.
#[derive(Clone, Copy, Debug)]
pub struct Role {
    /// Start year (or `"2015"`).
    pub start: &'static str,
    /// End year, or `"present"`.
    pub end: &'static str,
    /// Role title / description.
    pub description: &'static str,
    /// What the role did, in order; renderers without dates spread them
    /// evenly across the role's years.
    pub highlights: &'static [Highlight],
}

/// One thing a [`Role`] did, with a public reference when there is one.
#[derive(Clone, Copy, Debug)]
pub struct Highlight {
    /// One-line caption.
    pub text: &'static str,
    /// Public page about the subject.
    pub link: Option<&'static str>,
}

const fn note(text: &'static str) -> Highlight {
    Highlight { text, link: None }
}

const fn linked(text: &'static str, link: &'static str) -> Highlight {
    Highlight {
        text,
        link: Some(link),
    }
}

/// A company/school and the roles held there.
#[derive(Clone, Copy, Debug)]
pub struct Experience {
    /// Organization name.
    pub company: &'static str,
    /// Roles, most recent first.
    pub roles: &'static [Role],
}

/// The project catalog, grouped by subject. Ported from `ProjectsWrapper.vue`.
pub fn projects() -> &'static [Category] {
    PROJECTS
}

/// The site's own history, oldest first: the trunk the projects branch from.
pub fn site_milestones() -> &'static [Milestone] {
    SITE_MILESTONES
}

static SITE_MILESTONES: &[Milestone] = &[
    milestone(date(2022, 9, 3), MilestoneKind::Start, "first commit"),
    milestone(date(2023, 7, 9), MilestoneKind::Change, "rebuilt in Nuxt"),
    milestone(date(2026, 6, 16), MilestoneKind::Change, "rebuilt in Rust on panel-kit"),
];

/// The experience list, most recent first. Ported from `ExperienceList.vue`.
pub fn experiences() -> &'static [Experience] {
    EXPERIENCES
}

/// Deterministic index into [`projects`]' flattened item list, derived from a
/// caller-supplied seed. The "random project" the background used to show is
/// chosen by the renderer (which owns RNG/time); core only provides the
/// flattened addressing so every skin agrees on what item `n` is.
pub fn project_count() -> usize {
    PROJECTS.iter().map(|c| c.items.len()).sum()
}

/// The `n`th project across all categories (wraps), with its category subject.
pub fn project_at(n: usize) -> Option<(&'static str, &'static Project)> {
    let total = project_count();
    if total == 0 {
        return None;
    }
    let mut idx = n % total;
    for cat in PROJECTS {
        if idx < cat.items.len() {
            return Some((cat.subject, &cat.items[idx]));
        }
        idx -= cat.items.len();
    }
    None
}

static PROJECTS: &[Category] = &[
    Category {
        subject: "libraries",
        items: &[
            Project {
                heading: "bird-nix",
                text: "Combinator library from \"To Mock a Mockingbird\" — I, M, K, B, C, W, S, V, Y — as pure Nix, with compiler, DSL, and property-based testing.",
                link: "/lib/bird-nix",
                links: &[
                    Link { label: "demo", url: "https://olivecasazza.github.io/bird-nix/" },
                    Link { label: "source", url: "https://github.com/olivecasazza/bird-nix" },
                    Link { label: "Hydra", url: "https://hydra.casazza.io/jobset/bird-nix/main" },
                ],
                milestones: &[
                    milestone(date(2026, 4, 20), MilestoneKind::Start, "first commit"),
                    milestone(date(2026, 4, 20), MilestoneKind::Change, "live REPL on this site"),
                ],
                active: true,
            },
            Project {
                heading: "consortium",
                text: "Rust rewrite of ClusterShell with PyO3 Python bindings. Ships a CLI plus adapters for Nix, Ansible, Slurm, Ray, and SkyPilot for parallel command execution across HPC clusters.",
                link: "/lib/consortium",
                links: &[
                    Link { label: "source", url: "https://github.com/olivecasazza/consortium" },
                    Link { label: "Hydra", url: "https://hydra.casazza.io/jobset/consortium/main" },
                    Link { label: "cachix", url: "https://consortium.cachix.org" },
                ],
                milestones: &[
                    milestone(date(2026, 1, 5), MilestoneKind::Start, "first commit"),
                    milestone(date(2026, 4, 13), MilestoneKind::Release, "v1.0.0"),
                    milestone(date(2026, 11, 4), MilestoneKind::Release, "adapters 0.3.2: slurm, ray, skypilot, nix, ansible"),
                ],
                active: true,
            },
            Project {
                heading: "panel-kit",
                text: "A window tiling layout manager library for Rust and WebAssembly, powering Native OS, HTML5 browser and Ratzilla/Ratatui terminal panel UI/UX. This site runs on panel-kit",
                link: "/src/panel-kit",
                links: &[
                    Link { label: "source", url: "https://github.com/olivecasazza/panel-kit" },
                    Link { label: "jump-cannon", url: "https://github.com/ocasazza/jump-cannon" },
                    Link { label: "definitely-not-crosswords", url: "https://github.com/olivecasazza/definitely-not-crosswords" },
                    Link { label: "bird-nix", url: "https://github.com/olivecasazza/bird-nix" },
                ],
                milestones: &[
                    milestone(date(2026, 6, 10), MilestoneKind::Start, "v0.1.0"),
                    milestone(date(2026, 6, 16), MilestoneKind::Change, "this site moves onto panel-kit"),
                    milestone(date(2026, 7, 28), MilestoneKind::Release, "v0.3.0"),
                    milestone(date(2026, 9, 16), MilestoneKind::Release, "v1.1.0"),
                    milestone(date(2026, 11, 21), MilestoneKind::Release, "v2.0.0: tiles lift, follow and swap"),
                ],
                active: true,
            },
        ],
    },
    Category {
        subject: "projects",
        items: &[
            Project {
                heading: "hephaestus",
                text: "Bare-metal Kubernetes operator reconciling MetalMachine and MetalMachinePool CRDs via IPMI/Redfish BMC control and Wake-on-LAN. Built on kube-rs with Prometheus metrics and a Helm chart.",
                link: "/src/hephaestus",
                links: &[
                    Link { label: "source", url: "https://github.com/casazza-info/hephaestus" },
                    Link { label: "Helm chart", url: "https://github.com/casazza-info/hephaestus/tree/main/charts/hephaestus" },
                    Link { label: "Hydra", url: "https://hydra.casazza.io/jobset/hephaestus/main" },
                    Link { label: "cachix", url: "https://hephaestus.cachix.org" },
                ],
                milestones: &[
                    milestone(date(2026, 4, 12), MilestoneKind::Start, "first commit"),
                    milestone(date(2026, 4, 20), MilestoneKind::Change, "case study on this site"),
                ],
                active: true,
            },
            Project {
                heading: "Flocking",
                text: "Boids algorithm with dynamic species configuration and real-time parameter tuning.",
                link: "/src/flock",
                links: &[
                    Link { label: "demo", url: "/src/flock" },
                    Link { label: "source", url: "https://github.com/olivecasazza/info/tree/main/wasm/flock" },
                ],
                milestones: &[
                    milestone(date(2022, 9, 4), MilestoneKind::Start, "boids in WASM"),
                    milestone(date(2026, 6, 16), MilestoneKind::Change, "ported to a Bevy panel"),
                ],
                active: false,
            },
            Project {
                heading: "Spot Gym",
                text: "Reinforcement-learned quadruped locomotion, replayed in the browser: the training physics (Rust/Rapier) compiled to WASM with in-browser ONNX inference, plus a dev-log of every reward exploit along the way.",
                link: "/src/spot",
                links: &[
                    // demo opens the full gym in a new tab (external URL ->
                    // target=_blank); the in-page panel shows a renderer-only embed.
                    Link { label: "demo", url: "https://spot.casazza.io" },
                    Link { label: "source", url: "https://github.com/olivecasazza/skypilot-env" },
                    Link { label: "walk replay", url: "https://app.rerun.io/?url=https://storage.googleapis.com/nixlab-spot-reruns/demos/spot-walk-current.rrd" },
                ],
                milestones: &[
                    milestone(date(2026, 5, 2), MilestoneKind::Start, "first commit"),
                    milestone(date(2026, 5, 3), MilestoneKind::Change, "physics replays in the browser"),
                ],
                active: true,
            },
            Project {
                heading: "Conduit",
                text: "Procedural 3D path generation with collision avoidance and random-walk routing.",
                link: "/src/pipedream",
                links: &[
                    Link { label: "demo", url: "/src/pipedream" },
                    Link { label: "source", url: "https://github.com/olivecasazza/info/tree/main/wasm/pipedream" },
                ],
                milestones: &[
                    milestone(date(2025, 12, 31), MilestoneKind::Start, "first commit, as ethernet-3dpipes"),
                    milestone(date(2026, 1, 11), MilestoneKind::Change, "renamed pipedream"),
                    milestone(date(2026, 6, 16), MilestoneKind::Change, "ported to a Bevy panel"),
                ],
                active: false,
            },
        ],
    },
    Category {
        subject: "notebooks",
        items: &[
            Project {
                heading: "Kinematics",
                text: "An analysis of the kinematics of robotic manipulator.",
                link: "/projects/notebooks/kinematics",
                links: &[Link {
                    label: "source",
                    url: "https://github.com/olivecasazza/SDSU-CS556-Workspace/blob/master/a4/p4.ipynb",
                }],
                milestones: &[
                    milestone(date(2019, 11, 30), MilestoneKind::Start, "first commit"),
                    milestone(date(2023, 11, 4), MilestoneKind::Change, "published to the notebooks site"),
                ],
                active: false,
            },
            Project {
                heading: "Inverse Kinematics Approximation",
                text: "Approximation of a 2d inverse kinematic function.",
                link: "/projects/notebooks/inverse-kinematic-approximations",
                links: &[Link {
                    label: "source",
                    url: "https://github.com/olivecasazza/SDSU-CS556-Workspace/blob/master/a3/Assignment%203%2C%20Part%202.ipynb",
                }],
                milestones: &[
                    milestone(date(2019, 11, 6), MilestoneKind::Start, "first commit"),
                    milestone(date(2023, 11, 4), MilestoneKind::Change, "published to the notebooks site"),
                ],
                active: false,
            },
            Project {
                heading: "Wigglystuff Demos",
                text: "Interactive Wigglystuff demos: parallel coordinates, hierarchical treemaps, and draggable polynomial phase portraits.",
                link: "/projects/notebooks/wigglystuff",
                links: &[Link {
                    label: "source",
                    url: "https://github.com/olivecasazza/notebooks/blob/main/content/pyodide/wigglystuff/wigglystuff_demos.py",
                }],
                milestones: &[milestone(date(2026, 5, 18), MilestoneKind::Start, "first commit")],
                active: false,
            },
        ],
    },
];

static EXPERIENCES: &[Experience] = &[
    Experience {
        company: "Schrödinger",
        roles: &[Role {
            start: "2024",
            end: "present",
            description: "Systems Engineer",
            highlights: &[
                note("macOS build-machine cluster management"),
                note("IdP; Okta, OIDC, OAuth 2.0/3LO"),
                note("GCP Infrastructure (assorted)"),
                note("Internal System Migrations (MDM, ITSM)"),
                note("PXE / Ansible Workstation Management"),
                note("heterogeneous inference deployments on consumer hardware (k8s, llmd, envoy, mlx)"),
            ],
        }],
    },
    Experience {
        company: "Nvidia",
        roles: &[Role {
            start: "2024",
            end: "2024",
            description: "Senior HPC Data Analyst",
            highlights: &[
                linked(
                    "validation work across 4 HPC clusters, Eos among them",
                    "https://blogs.nvidia.com/blog/eos/",
                ),
                note("health trends: GPU faults, node availability, job failures"),
                note("Excel and Splunk reporting"),
                linked("a Plotly plugin for Splunk", "https://plotly.com/"),
                note(
                    "classification of H200 cluster errors, with regex, all of them."
                ),
                note(
                    "drafted weekly reports on HPC cluster(s) health",
                ),
            ],
        }],
    },
    Experience {
        company: "Qualcomm",
        roles: &[
            Role {
                start: "2021",
                end: "2023",
                description: "Cloud Tools Software Engineer",
                highlights: &[
                    note("Kubernetes operator for physical test devices"),
                    note("on-demand secure remote connections to devices"),
                    note("region agnostic aws s3 query layer with caching and zip streams"),
                ],
            },
            Role {
                start: "2020",
                end: "2021",
                description: "Programmer Analyst",
                highlights: &[
                    note("search apm logging and tracing"),
                    note("elasticsearch data engineering and visualizations"),
                    note("observability and optimization for solrcloud search"),
                ],
            },
        ],
    },
    Experience {
        company: "San Diego State University",
        roles: &[Role {
            start: "2015",
            end: "2019",
            description: "Bachelor\u{2019}S Degree In Computer Science",
            highlights: &[],
        }],
    },
    Experience {
        company: "Voyager Space Technologies",
        roles: &[Role {
            start: "2018",
            end: "2019",
            description: "Full Stack Software Engineer",
            highlights: &[
                note("a cloud systems engineering platform"),
                note("reduce the time and cost required to design and engineer new satellites"),
            ],
        }],
    },
    Experience {
        company: "SDSU Rocket Project",
        roles: &[Role {
            start: "2015",
            end: "2018",
            description: "Systems and Avionics Engineer",
            highlights: &[
                note("rocketdyne LR-101 hotfire"),
                note("RUD on GAH (if you know you know)"),
            ],
        }],
    },
];
