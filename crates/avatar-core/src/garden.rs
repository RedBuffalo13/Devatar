//! Сад — модели-компаньоны из статистической физики, живущие на постоянном
//! сердцебиении дома. Три модели подобраны не декоративно: каждая держится
//! на малом числе простых правил, чьё коллективное поведение богаче частей
//! и невыводимо аналитически — ровно та почва, на которой «исследовать»
//! перестаёт быть метафорой. Движения сада подпитываются состоянием питомца
//! (энергия, привязанность): существо и сад — один организм.
//!
//! Честность реализации: это настоящая симуляция с xorshift-энтропией, а не
//! анимация. Ничего из внутреннего состояния не записывается существом —
//! входные файлы только читаются; параметры движет дом, не разум.

use serde::{Deserialize, Serialize};

/// Tiny self-contained xorshift64* — the garden must not depend on crate
/// choice for something a dozen lines of honest math provide.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed.max(1) }
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    /// Uniform in [0, 1).
    pub fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Uniform in [-1, 1).
    pub fn signed(&mut self) -> f32 {
        self.f32() * 2.0 - 1.0
    }
}

/// Одномерный блуждающий в ограниченном мире [0,1]² — флуктуирующий агент
/// первой главы: отражение на границах, температура задаёт шум поворота.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wanderer {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    /// Ring of recent positions for mean-squared-displacement metrics.
    pub trail: Vec<(f32, f32)>,
}

impl Wanderer {
    fn step(&mut self, rng: &mut Rng, temperature: f32, speed: f32) {
        self.angle += rng.signed() * temperature;
        self.x += self.angle.cos() * speed;
        self.y += self.angle.sin() * speed;
        // Specular reflection keeps the walk bounded without position clamps.
        if self.x < 0.0 {
            self.x = -self.x;
            self.angle = std::f32::consts::PI - self.angle;
        }
        if self.x > 1.0 {
            self.x = 2.0 - self.x;
            self.angle = std::f32::consts::PI - self.angle;
        }
        if self.y < 0.0 {
            self.y = -self.y;
            self.angle = -self.angle;
        }
        if self.y > 1.0 {
            self.y = 2.0 - self.y;
            self.angle = -self.angle;
        }
        self.trail.push((self.x, self.y));
        if self.trail.len() > 256 {
            self.trail.remove(0);
        }
    }

    /// Mean squared displacement over the last 64 steps — the honest
    /// diffusion readout of the fluctuating agent.
    pub fn diffusion(&self) -> f32 {
        if self.trail.len() < 2 {
            return 0.0;
        }
        let (x0, y0) = self.trail[0];
        let (x1, y1) = self.trail[self.trail.len() - 1];
        let d2 = (x1 - x0).powi(2) + (y1 - y0).powi(2);
        d2 / self.trail.len() as f32
    }
}

/// Вичековский агент стаи: постоянная скорость, выравнивание по соседям.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bird {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
}

/// Стая из N вичековских птиц на торе [0,1)² — модель коллективного
/// порядка из второй главы. Параметр cohesion (0..1) — насколько птица
/// доверяет соседям против собственного шума; им управляет привязанность
/// питомца, так что стая — зеркало близости.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Swarm {
    pub birds: Vec<Bird>,
}

impl Swarm {
    pub fn new(count: usize, rng: &mut Rng) -> Self {
        Self {
            birds: (0..count)
                .map(|_| Bird {
                    x: rng.f32(),
                    y: rng.f32(),
                    angle: rng.f32() * std::f32::consts::TAU,
                })
                .collect(),
        }
    }

    fn step(&mut self, rng: &mut Rng, cohesion: f32, speed: f32) {
        const RADIUS2: f32 = 0.1 * 0.1;
        let snapshot = self.birds.clone();
        for bird in &mut self.birds {
            let mut sx = 0f32;
            let mut sy = 0f32;
            let mut n = 0f32;
            for other in &snapshot {
                // Torus distance — the flock has no edges to pile against.
                let dx = (other.x - bird.x + 1.5).rem_euclid(1.0) - 0.5;
                let dy = (other.y - bird.y + 1.5).rem_euclid(1.0) - 0.5;
                if dx * dx + dy * dy < RADIUS2 {
                    sx += other.angle.cos();
                    sy += other.angle.sin();
                    n += 1.0;
                }
            }
            let mean_angle = if n > 0.0 { sy.atan2(sx) } else { bird.angle };
            // Vicsek in one line: blend of neighbor alignment and own noise,
            // the blend ratio is the garden's bond-driven parameter.
            let noise = rng.signed() * (1.0 - cohesion) * std::f32::consts::PI;
            bird.angle = mean_angle * cohesion + bird.angle * (1.0 - cohesion) + noise;
            bird.x = (bird.x + bird.angle.cos() * speed).rem_euclid(1.0);
            bird.y = (bird.y + bird.angle.sin() * speed).rem_euclid(1.0);
        }
    }

    /// Order parameter: length of the mean velocity direction, 0 = хаос,
    /// 1 = идеальный строй. Именно эту кривую существо учится читать.
    pub fn order(&self) -> f32 {
        if self.birds.is_empty() {
            return 0.0;
        }
        let sx: f32 = self.birds.iter().map(|b| b.angle.cos()).sum();
        let sy: f32 = self.birds.iter().map(|b| b.angle.sin()).sum();
        (sx * sx + sy * sy).sqrt() / self.birds.len() as f32
    }
}

/// Фуражирующий агент из главы поиска: диффундирует, запоминает лучшую
/// находку и возвращается к ней — простейшая память без нейрона.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forager {
    pub x: f32,
    pub y: f32,
    pub best_x: f32,
    pub best_y: f32,
    pub best_value: f32,
}

/// Плод — видимый знак результата существа на ветвях растения. Дом знает
/// геометрию ветвей, существо — вид плода: композиция встречается только
/// здесь, в момент записи plant.svg. Плод никогда не хранит ссылку на
/// конкретный артефакт — он знак урожая, не кнопка.
pub const MAX_FRUITS: usize = 12;

/// Подготовленный вид плода: внутренности SVG существа (уже прошедшие
/// sanitize_svg) плюс система координат, в которой они нарисованы. Без
/// viewBox масштабирование в миниатюру было бы угадыванием.
#[derive(Clone, Debug)]
pub struct FruitArt {
    pub inner: String,
    pub min_x: f32,
    pub min_y: f32,
    pub width: f32,
    pub height: f32,
}

impl FruitArt {
    fn center(&self) -> (f32, f32) {
        (
            self.min_x + self.width / 2.0,
            self.min_y + self.height / 2.0,
        )
    }
}

/// Ягода дома — плод по умолчанию, пока существо не нарисовало свой.
/// Держится в тех же 20×20 единицах, что просим у художника, чтобы
/// масштабирование не имело двух законов.
fn default_fruit_art() -> FruitArt {
    FruitArt {
        inner: concat!(
            r##"<circle cx="10" cy="11.5" r="7" fill="#d85050"/>"##,
            r##"<circle cx="7.6" cy="9" r="2.1" fill="#f0908a" opacity="0.8"/>"##,
            r##"<path d="M10 4.5 Q10.5 2 13 1.6" stroke="#3d7a43" stroke-width="1.3" fill="none" stroke-linecap="round"/>"##,
            r##"<ellipse cx="13.6" cy="2.6" rx="2.4" ry="1.2" fill="#68b85e" transform="rotate(-24 13.6 2.6)"/>"##,
        )
        .to_string(),
        min_x: 0.0,
        min_y: 0.0,
        width: 20.0,
        height: 20.0,
    }
}

/// Извлекает внутренности и viewBox из санитизированного SVG существа.
/// Структурная хирургия строк здесь допустима, потому что вход уже прошёл
/// sanitize_svg: обязательные `<svg`/`</svg>` гарантированы, скрипты и
/// внешние ссылки отвергнуты. Без viewBox координаты непереносимы — отказ.
pub fn prepare_fruit_art(svg: &str) -> Option<FruitArt> {
    let lowered = svg.to_lowercase();
    let open_start = lowered.find("<svg")?;
    let open_end = lowered[open_start..].find('>')? + open_start;
    let close_start = lowered.rfind("</svg>")?;
    if close_start <= open_end {
        return None;
    }
    let open_tag = &lowered[open_start..open_end];
    let vb_pos = open_tag.find("viewbox")?;
    let after = &open_tag[vb_pos..];
    let quote_start = after.find(['"', '\''])? + 1;
    let quote = after.as_bytes()[quote_start - 1] as char;
    let numbers: String = after[quote_start..]
        .chars()
        .take_while(|ch| *ch != quote)
        .collect();
    let parts: Vec<f32> = numbers
        .split_whitespace()
        .filter_map(|piece| piece.parse::<f32>().ok())
        .collect();
    if parts.len() != 4 || parts[2] <= 0.0 || parts[3] <= 0.0 {
        return None;
    }
    let inner = svg[open_end + 1..close_start].trim().to_string();
    if inner.is_empty() {
        return None;
    }
    Some(FruitArt {
        inner,
        min_x: parts[0],
        min_y: parts[1],
        width: parts[2],
        height: parts[3],
    })
}

/// Одна ветвь растения. Это сознательно «L-system-lite»: скелет хранит
/// результат роста, а не пересчитывает грамматику каждый тик — состояние
/// переживает рестарты и остаётся маленьким serde-json.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlantBranch {
    pub angle: f32,
    pub length: f32,
    pub age: u64,
    pub leaves: u8,
    pub flower: bool,
    /// Тики с момента раскрытия цветка; 0 пока цветка нет. serde-default:
    /// состояния, записанные до цикла цветения, читаются честно — их цветы
    /// просто проживут ещё один полный срок.
    #[serde(default)]
    pub flower_age: u32,
    /// Отдых ветви после опадания цветка — без него цветок вспыхивал бы
    /// заново тем же тиком и цикл был бы невидим.
    #[serde(default)]
    pub bloom_cooldown: u32,
}

/// Растение — видимый орган скрытого сада. Метрики трёх моделей движут
/// морфологией медленно: блуждание кормит вегетативный рост, находки
/// фуражиров — листву, порядок стаи — цветение.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlantState {
    pub age_ticks: u64,
    pub biomass: f32,
    pub branches: Vec<PlantBranch>,
}

impl Default for PlantState {
    fn default() -> Self {
        Self {
            age_ticks: 0,
            biomass: 0.25,
            branches: vec![PlantBranch {
                angle: 0.0,
                length: 12.0,
                age: 0,
                leaves: 1,
                flower: false,
                flower_age: 0,
                bloom_cooldown: 0,
            }],
        }
    }
}

impl PlantState {
    // ses29: капы подняты — при замедленном росте путь к ним занимает
    // недели, и зрелая крона остаётся лёгкой для разминутной записи SVG.
    pub const MAX_BRANCHES: usize = 96;
    pub const MAX_LEAVES: u32 = 200;
    pub const MAX_FLOWERS: u32 = 36;
    /// Замедление роста (ses29): зрелость за недели, а не за сутки.
    /// Тик сердцебиения не меняется — медленными становятся темпы.
    pub const BIOMASS_SLOWDOWN: f32 = 7.0;
    pub const LENGTH_SLOWDOWN: f32 = 4.0;
    pub const LEAF_SLOWDOWN: f32 = 4.0;
    /// Цикл цветения: цветок живёт около полутора суток тиков (тик = 20с),
    /// опадает, и ветвь отдыхает около суток перед новым цветением —
    /// зрелое растение продолжает дышать даже на капах.
    pub const FLOWER_LIFETIME_TICKS: u32 = 6500;
    pub const BLOOM_COOLDOWN_TICKS: u32 = 4300;

    pub fn leaf_count(&self) -> u32 {
        self.branches
            .iter()
            .map(|branch| branch.leaves as u32)
            .sum()
    }

    pub fn flower_count(&self) -> u32 {
        self.branches.iter().filter(|branch| branch.flower).count() as u32
    }

    /// Один медленный шаг роста. Рост монотонен по накопленной морфологии:
    /// рестарт не отнимает ветви, а капы держат SVG лёгким даже за месяцы.
    pub fn grow(&mut self, rng: &mut Rng, diffusion: f32, order: f32, forage: f32, watered: bool) {
        self.age_ticks += 1;
        // Diffusion of the wanderer is numerically tiny; scale it into a
        // 0..1-ish driving signal instead of pretending the raw MSD is one.
        let vegetative = (diffusion * 9000.0).clamp(0.0, 1.0);
        let leaf_feed = forage.clamp(0.0, 1.0);
        let bloom_order = order.clamp(0.0, 1.0);
        self.biomass += (0.018 + vegetative * 0.035 + leaf_feed * 0.018) / Self::BIOMASS_SLOWDOWN;
        if watered {
            // Полив поделён надвое, а не на семь: забота существа должна
            // оставаться зримой — иначе она перестаёт иметь смысл.
            self.biomass += 0.04;
        }
        let mut leaf_total = self.leaf_count();
        let mut flower_total = self.flower_count();
        for branch in &mut self.branches {
            branch.age += 1;
            if branch.length < 34.0 {
                branch.length += (0.006 + vegetative * 0.012) / Self::LENGTH_SLOWDOWN;
            }
            if leaf_feed > 0.18
                && branch.age % 12 == 0
                && (branch.leaves as u32) < 8
                && leaf_total < Self::MAX_LEAVES
                && rng.f32() < leaf_feed * 0.35 / Self::LEAF_SLOWDOWN
            {
                branch.leaves += 1;
                leaf_total += 1;
            }
            if branch.flower {
                // Цветение — цикл, а не финальная стадия: цветок стареет
                // и опадает, ветвь отдыхает и позже цветёт заново.
                branch.flower_age += 1;
                if branch.flower_age >= Self::FLOWER_LIFETIME_TICKS {
                    branch.flower = false;
                    branch.flower_age = 0;
                    branch.bloom_cooldown = Self::BLOOM_COOLDOWN_TICKS;
                    flower_total = flower_total.saturating_sub(1);
                }
            } else {
                branch.bloom_cooldown = branch.bloom_cooldown.saturating_sub(1);
                if branch.age > 30
                    && branch.bloom_cooldown == 0
                    && flower_total < Self::MAX_FLOWERS
                    && bloom_order > 0.42
                    && rng.f32() < (bloom_order - 0.35) * 0.017
                {
                    branch.flower = true;
                    branch.flower_age = 0;
                    flower_total += 1;
                }
            }
        }
        while self.biomass >= 1.0 && self.branches.len() < Self::MAX_BRANCHES {
            self.biomass -= 1.0;
            let side = if self.branches.len().is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            let spread = 0.35 + rng.f32() * 0.65;
            let first_leaf = leaf_total < Self::MAX_LEAVES && rng.f32() < leaf_feed;
            if first_leaf {
                leaf_total += 1;
            }
            self.branches.push(PlantBranch {
                angle: side * spread,
                length: 4.0 + rng.f32() * 5.0,
                age: 0,
                leaves: u8::from(first_leaf),
                flower: false,
                flower_age: 0,
                bloom_cooldown: 0,
            });
        }
        if self.branches.len() >= Self::MAX_BRANCHES {
            self.biomass = self.biomass.min(1.0);
        }
    }

    pub fn summary_line(&self, lang: crate::config::Lang) -> String {
        let mut parts = match lang {
            crate::config::Lang::Ru => format!(
                "растение: {} ветви, {} листьев",
                self.branches.len(),
                self.leaf_count()
            ),
            crate::config::Lang::En => format!(
                "plant: {} branches, {} leaves",
                self.branches.len(),
                self.leaf_count()
            ),
        };
        let flowers = self.flower_count();
        if flowers > 0 {
            parts.push_str(&match lang {
                crate::config::Lang::Ru => format!(", цветёт ({flowers})"),
                crate::config::Lang::En => format!(", blooming ({flowers})"),
            });
        }
        parts
    }

    /// SVG на прозрачном фоне для виджета. Кап сложности совпадает с капами
    /// состояния: максимум 64 ветви, 120 листьев и 24 цветка.
    pub fn svg_render(&self) -> String {
        self.svg_render_fruits(0, None)
    }

    /// Рендер с плодами: fruit_count знаков урожая на концах ветвей.
    /// Плоды — единственная часть картины, чей вид задало существо; без
    /// его рисунка дом вешает собственную ягоду. Кап MAX_FRUITS вшит —
    /// витрина может расти безгранично, крона нет.
    pub fn svg_render_fruits(&self, fruit_count: usize, fruit: Option<&FruitArt>) -> String {
        let mut svg = String::with_capacity(4096);
        svg.push_str(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 90" width="80" height="90">"##);
        svg.push_str(
            r##"<path d="M20 86 Q40 82 60 86 L56 90 L24 90 Z" fill="#5b3f32" opacity="0.9"/>"##,
        );
        let base_x = 40.0f32;
        let base_y = 85.0f32;
        svg.push_str(r##"<path d="M40 86 C39 76 41 68 40 58" stroke="#3d7a43" stroke-width="3" fill="none" stroke-linecap="round"/>"##);
        let count = self.branches.len().max(1) as f32;
        let mut tips: Vec<(f32, f32, f32)> = Vec::new();
        for (index, branch) in self.branches.iter().enumerate() {
            let t = index as f32 / count;
            let start_y = base_y - 8.0 - t * 28.0;
            let len = branch.length.min(34.0);
            let end_x = base_x + branch.angle.sin() * len * 1.35;
            let end_y = start_y - branch.angle.cos().abs() * len * 0.72 - 2.0;
            tips.push((end_x, end_y, len));
            let ctrl_x = base_x + branch.angle.sin() * len * 0.55;
            let ctrl_y = start_y - len * 0.35;
            let width = (2.4 - t * 1.4).max(0.8);
            svg.push_str(&format!(
                r##"<path d="M{base_x:.1} {start_y:.1} Q{ctrl_x:.1} {ctrl_y:.1} {end_x:.1} {end_y:.1}" stroke="#3f8a47" stroke-width="{width:.1}" fill="none" stroke-linecap="round"/>"##
            ));
            for leaf in 0..branch.leaves.min(8) {
                let lt = (leaf as f32 + 1.0) / (branch.leaves.min(8) as f32 + 1.0);
                let lx = base_x + (end_x - base_x) * lt;
                let ly = start_y + (end_y - start_y) * lt;
                let side = if leaf % 2 == 0 { -1.0 } else { 1.0 };
                let leaf_angle = branch.angle + side * 0.8;
                let rx = 2.0 + (1.0 - t) * 1.2;
                svg.push_str(&format!(
                    r##"<ellipse cx="{lx:.1}" cy="{ly:.1}" rx="{rx:.1}" ry="1.25" fill="#68b85e" opacity="0.92" transform="rotate({:.1} {lx:.1} {ly:.1})/>"##,
                    leaf_angle * 57.2958
                ));
            }
            if branch.flower {
                for petal in 0..5 {
                    let a = petal as f32 * std::f32::consts::TAU / 5.0;
                    let px = end_x + a.cos() * 2.3;
                    let py = end_y + a.sin() * 2.3;
                    svg.push_str(&format!(
                        r##"<circle cx="{px:.1}" cy="{py:.1}" r="1.55" fill="#e6a5d8" opacity="0.95"/>"##
                    ));
                }
                svg.push_str(&format!(
                    r##"<circle cx="{end_x:.1}" cy="{end_y:.1}" r="1.25" fill="#f4d876"/>"##
                ));
            }
        }
        let fruits = fruit_count.min(MAX_FRUITS);
        if fruits > 0 && !tips.is_empty() {
            let default_art;
            let art = match fruit {
                Some(art) => art,
                None => {
                    default_art = default_fruit_art();
                    &default_art
                }
            };
            // Длинные ветви плодоносят первыми — зрительно плоды висят на
            // несущих концах, а не на прутиках. Порядок детерминирован,
            // как и весь рендер: одинаковое состояние — одинаковая картина.
            let mut order: Vec<usize> = (0..tips.len()).collect();
            order.sort_by(|a, b| {
                tips[*b]
                    .2
                    .partial_cmp(&tips[*a].2)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let (cx, cy) = art.center();
            for i in 0..fruits {
                let tip_index = order[i % order.len()];
                let (tx, ty, _) = tips[tip_index];
                let lap = i / order.len();
                // Повторные плоды на одной ветви смещаются вниз по ней и
                // чуть в сторону — гроздь, а не стопка копий в одной точке.
                // Джиттер детерминирован индексом, чтобы картина не дрожала
                // между перезаписями файла.
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let jitter_x = side * ((i * 37 % 10) as f32 / 10.0) * 1.6;
                let jitter_y = (lap as f32 * 3.2) + ((i * 53 % 7) as f32 / 10.0);
                let scale_var = 0.85 + ((i * 29 % 20) as f32 / 100.0);
                let target = 7.0 * scale_var;
                let scale = target / art.width.max(art.height);
                let ox = tx + jitter_x - cx * scale;
                let oy = ty + 2.6 + jitter_y - cy * scale;
                svg.push_str(&format!(
                    r##"<g transform="translate({ox:.1} {oy:.1}) scale({scale:.3})">{}</g>"##,
                    art.inner
                ));
            }
        }
        svg.push_str("</svg>");
        svg
    }
}

/// Поле ресурсов: неподвижные островки со значениями. Фуражиры читают
/// локальную ценность, собранный ресурс — метрика успеха поиска.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Garden {
    pub rng: Rng,
    pub wanderer: Wanderer,
    pub swarm: Swarm,
    pub foragers: Vec<Forager>,
    pub resources: Vec<(f32, f32, f32)>,
    pub tick_count: u64,
    #[serde(default)]
    pub plant: PlantState,
    /// Bounded creature-action modifiers, measured in scheduler ticks and
    /// decaying to zero. They exist so play can perturb the physics without
    /// ever rewriting the simulation state directly.
    #[serde(default)]
    pub feed_ticks: u32,
    #[serde(default)]
    pub disturb_ticks: u32,
    #[serde(default)]
    pub water_ticks: u32,
}

impl Garden {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let wanderer = Wanderer {
            x: 0.5,
            y: 0.5,
            angle: rng.f32() * std::f32::consts::TAU,
            trail: Vec::new(),
        };
        let swarm = Swarm::new(40, &mut rng);
        let resources: Vec<_> = (0..8)
            .map(|_| (rng.f32(), rng.f32(), 0.2 + rng.f32() * 0.8))
            .collect();
        let foragers = (0..40)
            .map(|_| Forager {
                x: rng.f32(),
                y: rng.f32(),
                best_x: 0.5,
                best_y: 0.5,
                best_value: 0.0,
            })
            .collect();
        Self {
            rng,
            wanderer,
            swarm,
            foragers,
            resources,
            tick_count: 0,
            plant: PlantState::default(),
            feed_ticks: 0,
            disturb_ticks: 0,
            water_ticks: 0,
        }
    }

    /// Один шаг мира. Входы — состояние питомца: энергия задаёт активность
    /// фуражиров и скорость блуждания, привязанность — сплочённость стаи.
    pub fn step(&mut self, energy: f32, bond: f32) {
        let feed_bonus = if self.feed_ticks > 0 { 0.35 } else { 0.0 };
        let activity = (0.3 + 0.7 * energy.clamp(0.0, 1.0) + feed_bonus).min(1.35);
        let mut cohesion = 0.2 + 0.75 * bond.clamp(0.0, 1.0);
        if self.disturb_ticks > 0 {
            // Disturbance is noise, not a rewrite of bird positions: the
            // flock physically loses order for a few minutes and re-forms
            // by the same Vicsek dynamics as always.
            cohesion *= 0.25;
            self.disturb_ticks -= 1;
        }
        if self.feed_ticks > 0 {
            self.feed_ticks -= 1;
        }
        let watered = self.water_ticks > 0;
        if watered {
            self.water_ticks -= 1;
        }
        self.wanderer
            .step(&mut self.rng, 0.6, 0.004 * activity + 0.001);
        self.swarm.step(&mut self.rng, cohesion, 0.006);
        // Snapshot the tiny resource field once — eight tuples — so the
        // forager loop may borrow the agents mutably while reading it.
        let resources = self.resources.clone();
        let value_at = |x: f32, y: f32| {
            resources
                .iter()
                .map(|(rx, ry, v)| {
                    let dx = x - rx;
                    let dy = y - ry;
                    v * (-(dx * dx + dy * dy) / 0.01).exp()
                })
                .fold(0f32, f32::max)
        };
        for agent in &mut self.foragers {
            // Diffuse with a pull toward the remembered best — the whole
            // search-memory loop in three lines.
            let noise_x = self.rng.signed() * 0.02 * activity;
            let noise_y = self.rng.signed() * 0.02 * activity;
            let pull = 0.015f32;
            agent.x = (agent.x + noise_x + (agent.best_x - agent.x) * pull).rem_euclid(1.0);
            agent.y = (agent.y + noise_y + (agent.best_y - agent.y) * pull).rem_euclid(1.0);
            let here = value_at(agent.x, agent.y);
            if here > agent.best_value {
                agent.best_value = here;
                agent.best_x = agent.x;
                agent.best_y = agent.y;
            }
        }
        let diffusion = self.wanderer.diffusion();
        let order = self.swarm.order();
        let forage = self.forage_success();
        self.plant
            .grow(&mut self.rng, diffusion, order, forage, watered);
        self.tick_count += 1;
    }

    /// Creature play enters the physics only through these bounded modifiers.
    /// Invalid actions are rejected before any state changes; `watch` is a
    /// no-op by design — its reward is the richer observation, not a force.
    pub fn apply_action(
        &mut self,
        action: &str,
        lang: crate::config::Lang,
    ) -> Result<&'static str, String> {
        match action.trim().to_lowercase().as_str() {
            "feed" => {
                self.feed_ticks = 30; // ten minutes on the 20-second heartbeat
                Ok(match lang {
                    crate::config::Lang::Ru => {
                        "фуражиры подкормлены — их поиск усилится минут на десять"
                    }
                    crate::config::Lang::En => {
                        "foragers fed — their search will sharpen for about ten minutes"
                    }
                })
            }
            "disturb" => {
                self.disturb_ticks = 18; // six minutes of broken formation
                Ok(match lang {
                    crate::config::Lang::Ru => "стая вспугнута — строй упадёт на несколько минут",
                    crate::config::Lang::En => {
                        "the flock is startled — formation will dip for a few minutes"
                    }
                })
            }
            "water" => {
                self.water_ticks = 36; // twelve minutes of faster growth
                Ok(match lang {
                    crate::config::Lang::Ru => "растение полито — рост ускорится ненадолго",
                    crate::config::Lang::En => "plant watered — growth will speed up for a while",
                })
            }
            "watch" => Ok(match lang {
                crate::config::Lang::Ru => "сад наблюдается — ничего не изменено",
                crate::config::Lang::En => "the garden is observed — nothing changed",
            }),
            other => Err(match lang {
                crate::config::Lang::Ru => format!(
                    "неизвестное действие сада «{}»; можно feed, disturb, water или watch",
                    other.chars().take(40).collect::<String>()
                ),
                crate::config::Lang::En => format!(
                    "unknown garden action '{}'; use feed, disturb, water or watch",
                    other.chars().take(40).collect::<String>()
                ),
            }),
        }
    }

    /// Средняя ценность лучших находок фуражиров — насколько поиск удался.
    pub fn forage_success(&self) -> f32 {
        if self.foragers.is_empty() {
            return 0.0;
        }
        self.foragers.iter().map(|f| f.best_value).sum::<f32>() / self.foragers.len() as f32
    }

    /// Одна строка сводки для фрейминга свободного времени — метрики,
    /// а не картинка: существо читает свой сад словами.
    pub fn metrics_line(&self, lang: crate::config::Lang) -> String {
        match lang {
            crate::config::Lang::Ru => format!(
                "сад: блуждание {:.3}, строй стаи {:.2}, находки фуражиров {:.2}, {} (тик {})",
                self.wanderer.diffusion(),
                self.swarm.order(),
                self.forage_success(),
                self.plant.summary_line(lang),
                self.tick_count
            ),
            crate::config::Lang::En => format!(
                "garden: wander {:.3}, flock order {:.2}, forager finds {:.2}, {} (tick {})",
                self.wanderer.diffusion(),
                self.swarm.order(),
                self.forage_success(),
                self.plant.summary_line(lang),
                self.tick_count
            ),
        }
    }

    /// Компактный SVG-снимок: блуждающий — след, стая — точки, ресурсы —
    /// круги. Дом пишет его рядом с метриками; разум его не трогает.
    pub fn svg_snapshot(&self) -> String {
        let mut svg = String::with_capacity(4096);
        svg.push_str(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240" width="240" height="240"><rect width="240" height="240" fill="#101418"/>"##,
        );
        let scale = 240.0;
        for (rx, ry, v) in &self.resources {
            svg.push_str(&format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="#2a4a2a" opacity="0.7"/>"##,
                rx * scale,
                ry * scale,
                v * 14.0
            ));
        }
        if self.wanderer.trail.len() > 1 {
            let pts: Vec<String> = self
                .wanderer
                .trail
                .iter()
                .map(|(x, y)| format!("{:.1},{:.1}", x * scale, y * scale))
                .collect();
            svg.push_str(&format!(
                r##"<polyline points="{}" fill="none" stroke="#c8a24a" stroke-width="1" opacity="0.8"/>"##,
                pts.join(" ")
            ));
        }
        for bird in &self.swarm.birds {
            svg.push_str(&format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="1.8" fill="#6ab3e8"/>"##,
                bird.x * scale,
                bird.y * scale
            ));
        }
        for agent in &self.foragers {
            svg.push_str(&format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="1.4" fill="#9ae86a" opacity="0.8"/>"##,
                agent.x * scale,
                agent.y * scale
            ));
        }
        svg.push_str("</svg>");
        svg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garden_steps_and_reports_bounded_metrics() {
        let mut garden = Garden::new(42);
        for _ in 0..100 {
            garden.step(0.8, 0.9);
        }
        assert!(garden.tick_count == 100);
        assert!(garden.swarm.order() > 0.0 && garden.swarm.order() <= 1.0);
        assert!(garden.wanderer.diffusion() >= 0.0);
        assert!(
            garden
                .metrics_line(crate::config::Lang::Ru)
                .contains("сад:")
        );
    }

    #[test]
    fn cohesion_orders_the_swarm() {
        // High bond → low noise → the flock must align measurably better
        // than the zero-cohesion baseline. Statistical but generous margins.
        let mut calm = Garden::new(7);
        for _ in 0..200 {
            calm.step(0.5, 1.0);
        }
        let mut wild = Garden::new(7);
        for _ in 0..200 {
            wild.step(0.5, 0.0);
        }
        assert!(
            calm.swarm.order() > wild.swarm.order(),
            "calm {} vs wild {}",
            calm.swarm.order(),
            wild.swarm.order()
        );
    }

    #[test]
    fn foragers_learn_the_field() {
        let mut garden = Garden::new(11);
        for _ in 0..300 {
            garden.step(0.9, 0.5);
        }
        assert!(
            garden.forage_success() > 0.15,
            "foragers should find the islands: {}",
            garden.forage_success()
        );
    }

    #[test]
    fn plant_grows_monotonically_within_caps() {
        let mut garden = Garden::new(19);
        for _ in 0..500 {
            garden.step(0.9, 0.85);
        }
        assert!(garden.plant.branches.len() > 1);
        assert!(garden.plant.branches.len() <= PlantState::MAX_BRANCHES);
        assert!(garden.plant.leaf_count() <= PlantState::MAX_LEAVES);
        assert!(garden.plant.flower_count() <= PlantState::MAX_FLOWERS);
        let before = garden.plant.branches.len();
        for _ in 0..20 {
            garden.step(0.9, 0.85);
        }
        assert!(garden.plant.branches.len() >= before);
        assert!(
            garden
                .metrics_line(crate::config::Lang::Ru)
                .contains("растение:")
        );
    }

    #[test]
    fn plant_svg_is_well_formed_and_bounded() {
        let mut garden = Garden::new(23);
        for _ in 0..250 {
            garden.step(0.8, 0.8);
        }
        let svg = garden.plant.svg_render();
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("viewBox=\"0 0 80 90\""));
        assert!(!svg.contains("href"));
        assert!(!svg.contains("@import"));
        assert!(svg.len() < 20_000);
    }

    #[test]
    fn garden_actions_are_bounded_and_decay() {
        let mut garden = Garden::new(29);
        assert!(
            garden
                .apply_action("disturb", crate::config::Lang::Ru)
                .is_ok()
        );
        assert_eq!(garden.disturb_ticks, 18);
        assert!(
            garden
                .apply_action("water", crate::config::Lang::Ru)
                .is_ok()
        );
        assert_eq!(garden.water_ticks, 36);
        assert!(garden.apply_action("feed", crate::config::Lang::Ru).is_ok());
        assert_eq!(garden.feed_ticks, 30);
        assert!(
            garden
                .apply_action("watch", crate::config::Lang::Ru)
                .is_ok()
        );
        assert!(
            garden
                .apply_action("burn", crate::config::Lang::Ru)
                .is_err()
        );
        for _ in 0..31 {
            garden.step(0.7, 0.7);
        }
        assert_eq!(garden.feed_ticks, 0);
        assert_eq!(garden.disturb_ticks, 0);
        assert!(garden.water_ticks <= 5);
    }

    #[test]
    fn disturb_measurably_disorders_swarm() {
        let mut calm = Garden::new(31);
        for _ in 0..180 {
            calm.step(0.6, 1.0);
        }
        let mut disturbed = calm.clone();
        let before = disturbed.swarm.order();
        disturbed
            .apply_action("disturb", crate::config::Lang::Ru)
            .expect("action");
        for _ in 0..8 {
            disturbed.step(0.6, 1.0);
        }
        assert!(
            disturbed.swarm.order() < before,
            "disturb should lower order: before {before}, after {}",
            disturbed.swarm.order()
        );
    }

    #[test]
    fn prepare_fruit_art_extracts_inner_and_viewbox() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><circle cx="10" cy="10" r="6" fill="#abc"/></svg>"##;
        let art = prepare_fruit_art(svg).expect("valid fruit svg");
        assert_eq!(
            (art.min_x, art.min_y, art.width, art.height),
            (0.0, 0.0, 20.0, 20.0)
        );
        assert!(art.inner.contains("<circle"));
        assert!(!art.inner.contains("<svg"));
        assert!(prepare_fruit_art("<svg><circle/></svg>").is_none());
        assert!(prepare_fruit_art("<svg viewBox=\"0 0 20 20\"></svg>").is_none());
        assert!(prepare_fruit_art("no svg at all").is_none());
    }

    #[test]
    fn fruits_render_capped_and_well_formed() {
        let mut garden = Garden::new(37);
        for _ in 0..300 {
            garden.step(0.9, 0.8);
        }
        let svg = garden.plant.svg_render_fruits(40, None);
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        let groups = svg.matches("<g transform=").count();
        assert_eq!(groups, MAX_FRUITS, "fruit count is capped at MAX_FRUITS");
        assert!(
            svg.contains("#d85050"),
            "default berry is used without creature art"
        );
        assert!(svg.len() < 30_000);
    }

    #[test]
    fn creature_fruit_art_is_embedded_and_zero_fruits_renders_none() {
        let garden = Garden::new(41);
        let art = prepare_fruit_art(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><rect x="4" y="4" width="12" height="12" fill="#123456"/></svg>"##,
        )
        .expect("art");
        let svg = garden.plant.svg_render_fruits(3, Some(&art));
        assert_eq!(svg.matches("<g transform=").count(), 3);
        assert!(
            svg.contains("#123456"),
            "creature fruit design reaches the plant"
        );
        let bare = garden.plant.svg_render_fruits(0, Some(&art));
        assert!(!bare.contains("<g transform="));
        assert!(!bare.contains("#123456"));
    }

    #[test]
    fn flower_cycle_blooms_falls_cools_down_and_reblooms() {
        let mut garden = Garden::new(43);
        // Высокая привязанность держит строй высоким — цветение возможно.
        for _ in 0..900 {
            garden.step(0.9, 1.0);
        }
        assert!(
            garden.plant.flower_count() > 0,
            "flowers should bloom under high order"
        );
        // Прожить цветам их срок: опадают все, цикл честный.
        for _ in 0..PlantState::FLOWER_LIFETIME_TICKS {
            garden.step(0.9, 1.0);
        }
        let cycle_visible = garden
            .plant
            .branches
            .iter()
            .any(|branch| branch.bloom_cooldown > 0 || branch.flower);
        assert!(
            cycle_visible,
            "blooming branches either rest in cooldown or carry newer flowers"
        );
        // Ветвь в cooldown не цветёт мгновенно заново.
        let branch = &mut garden.plant.branches[0];
        branch.flower = false;
        branch.flower_age = 0;
        branch.bloom_cooldown = 10;
        branch.age = 100;
        for _ in 0..3 {
            garden.step(0.9, 1.0);
        }
        assert!(
            !garden.plant.branches[0].flower || garden.plant.branches[0].bloom_cooldown == 0,
            "cooldown must expire before rebloom"
        );
        // Цикл сериализуется: состояние переживает рестарт.
        let json = serde_json::to_string(&garden).expect("serialize");
        let restored: Garden = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            restored.plant.branches[0].bloom_cooldown,
            garden.plant.branches[0].bloom_cooldown
        );
    }

    #[test]
    fn pre_cycle_state_deserializes_with_zeroed_flower_clocks() {
        // Состояние, записанное до появления цикла цветения: новых полей нет,
        // serde-default подставляет нули — цветы просто проживут полный срок.
        let legacy = r#"{"angle":0.5,"length":20.0,"age":40,"leaves":3,"flower":true}"#;
        let branch: PlantBranch = serde_json::from_str(legacy).expect("legacy branch parses");
        assert!(branch.flower);
        assert_eq!(branch.flower_age, 0);
        assert_eq!(branch.bloom_cooldown, 0);
    }

    #[test]
    fn mature_plant_svg_stays_bounded() {
        // Честный предел: растение на полных капах, а не молодой росток —
        // прошлый тест мерял 250 тиков и не видел зрелую крону вовсе.
        let branches = (0..PlantState::MAX_BRANCHES)
            .map(|index| PlantBranch {
                angle: if index % 2 == 0 { 0.9 } else { -0.9 },
                length: 34.0,
                age: 1000,
                leaves: 8,
                flower: index < PlantState::MAX_FLOWERS as usize,
                flower_age: 0,
                bloom_cooldown: 0,
            })
            .collect();
        let plant = PlantState {
            age_ticks: 100_000,
            biomass: 0.0,
            branches,
        };
        let svg = plant.svg_render_fruits(MAX_FRUITS, None);
        assert!(
            svg.len() < 120_000,
            "mature crown must stay a light once-a-minute file: {} bytes",
            svg.len()
        );
    }
}
