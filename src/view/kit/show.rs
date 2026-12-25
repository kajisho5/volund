//! The list of pictures of sound. In the window of a product, they are picked by `look` in `[[readout]]`. Only the ones that are used go into the product

use super::{Entry, LARGE, fire, grain, graph, light, own, solid, water};
use crate::view::gauge::{Gauge, Reads, Scale};
use crate::view::line::Area;
use crate::view::piece::Piece;

/// Height of a picture, with the space above and below
pub const HIGH: f32 = 246.0;
const SIDE: f32 = 16.0;

/// Makes one of the size it is given
pub type Make = fn(f32, f32) -> Box<dyn Piece>;

pub fn plot(wide: f32, high: f32) -> Area {
    Area { x0: SIDE, y0: 8.0, x1: wide - SIDE, y1: high - 8.0 }
}
/// One line for product windows
pub const fn gauge(name: &'static str, make: fn(&Scale) -> Box<dyn Piece>) -> Gauge {
    Gauge { name, reads: Reads::Sound, area: (SIDE, 382.0 - SIDE), make }
}
macro_rules! make {
    (Life $of:ty) => {
        |wide, high| {
            let life = |w: f32, h: f32| -> Box<dyn $crate::view::kit::nature::Life> { Box::new(<$of>::new(w, h)) };
            Box::new($crate::view::kit::nature::Nature::new(life, (wide, high), $crate::view::kit::show::plot(wide, high)))
        }
    };
    ($hand:ident $draw:path) => {
        |wide, high| {
            let hand = $crate::view::kit::form::Hand::$hand;
            Box::new($crate::view::kit::form::Form::new($draw, hand, (wide, high), $crate::view::kit::show::plot(wide, high)))
        }
    };
}
macro_rules! shows {
    ($all:ident $makes:ident $($name:ident $word:literal [$en:literal, $ja:literal] [$say:literal, $setsumei:literal] $how:ident $draw:path;)*) => {
        $(pub const $name: Gauge = gauge($word, |scale| { let make: Make = make!($how $draw); make(scale.wide, HIGH) });)*
        pub const $all: &[Entry] = &[
            $(Entry { name: [$en, $ja], say: [$say, $setsumei], make: || { let make: Make = make!($how $draw); make(LARGE, HIGH) } }),*
        ];
        /// How to make them, in the same order as above
        pub const $makes: &[Make] = &[$(make!($how $draw)),*];
    };
}
/// For the parts that keep being added (more/), writes `GAUGE` and `ENTRY` together. For one picture of sound
macro_rules! show {
    ($word:literal [$en:literal, $ja:literal] [$say:literal, $setsumei:literal] $how:ident $draw:path) => {
        const MAKE: $crate::view::kit::show::Make = $crate::view::kit::show::make!($how $draw);
        pub const GAUGE: $crate::view::gauge::Gauge = $crate::view::kit::show::gauge($word, |scale| MAKE(scale.wide, $crate::view::kit::show::HIGH));
        pub const ENTRY: $crate::view::kit::Entry = $crate::view::kit::Entry {
            name: [$en, $ja], say: [$say, $setsumei], make: || MAKE($crate::view::kit::LARGE, $crate::view::kit::show::HIGH),
        };
    };
}
pub(crate) use {make, show};

shows! { OWN OWN_MAKES
    GLASS "glass" ["Cut glass", "カットガラス"] ["The wave, seen through cut glass. Loud notes crack it, and it heals. Tap to crack, drag to move", "カットガラス越しの波。強い音でひびが入り、ひとりでにふさがる。押すと割れ、引くと動く"] Life own::Glass;
    ANVIL "anvil" ["Anvil", "金床"] ["The hammer lands on every note. Tap to strike", "音が鳴るたびに槌が打つ。押しても打てる"] Life own::Anvil;
    BREATH "breath" ["Breath", "息"] ["Air parting around something that swells with the sound. Drag to move it", "音でふくらむものを、息がよけて流れる。引くと動く"] Life own::Breath;
    TIDE "tide" ["Tide", "潮"] ["Louder is higher water. Drag the moon and the tide follows", "音が大きいほど潮が満ちる。月を引くと、潮がついてくる"] Life own::Tide;
    WIRE "wire" ["One string", "1 本の弦"] ["One string, shaking in the shape of its harmonics. Pull it and let go", "倍音の形に震える 1 本の弦。つまんで離すと、はじける"] Life own::Wire;
    EMBER "ember" ["Embers", "熾火"] ["Coals that heat from the core. Drag to blow on them", "音で芯から熱くなる炭。なぞると、息を吹きかけたように燃える"] Life own::Ember;
}

shows! { NATURE NATURE_MAKES
    MARBLE "marble" ["Marbling", "墨流し"] ["Tap to drop ink. Hold for ink and water in turn. Drag to stir", "押すと墨が落ちる。押し続けると墨と水が交互に。なぞると混ざる"] Life water::Marble;
    PLUME "plume" ["Ink in water", "水に落ちたインク"] ["Twenty thousand grains of ink, sinking and unfolding. Tap to drop more", "2 万粒のインクが、沈みながら広がる。押すと落ちる"] Life grain::Plume;
    SWARM "swarm" ["Swarm", "群れ"] ["Ten thousand grains. They scatter on the bass and gather into a new shape", "1 万の粒。低い音で散り、次の形に集まる"] Life grain::Swarm;
    CAUSTICS "caustics" ["Light in water", "水の底の光"] ["Sunlight bent by the waves. Touch the surface", "波で曲がった日の光。水面に触れられる"] Life light::Caustics;
    AURORA "aurora" ["Aurora", "オーロラ"] ["A curtain as tall as the sound. Pull it aside", "音の大きさだけ伸びるカーテン。引くと寄る"] Life light::Aurora;
    BEAMS "beams" ["Beams", "光の筋"] ["One lamp, 25 beams, low to high. Drag the lamp", "1 つの明かりから 25 本。左が低い音。明かりは動かせる"] Life light::Beams;
    BEADS "beads" ["Droplets", "水滴"] ["Pull them, join them, or tap to add one", "引っぱる、くっつける、何もない所を押すと増える"] Life water::Beads;
    POOL "pool" ["Pool", "水面"] ["Touch the water. Hits fall as rain", "触ると波が立つ。音が来ると雨粒が落ちる"] Life water::Pool;
    FIRE "fire" ["Fire", "火"] ["Low notes burn left, high notes right. Your finger is a match", "左が低い音、右が高い音。指は火種になる"] Life fire::Fire;
    BOLT "bolt" ["Lightning", "雷"] ["It strikes where you touch", "触った所に落ちる"] Life fire::Bolt;
    SMOKE "smoke" ["Smoke", "煙"] ["Threads that come apart. Wave them away", "ほどけていく糸。手で払える"] Life fire::Smoke;
    SAND "sand" ["Sand", "砂"] ["Sand gathers where the plate stands still", "板の動かない所に、砂が集まる"] Life fire::Sand;
    GRASS "grass" ["Grass", "草"] ["Part it with your finger", "指で分けられる"] Life fire::Grass;
}
shows! { SOLID SOLID_MAKES
    WATERFALL "waterfall" ["Waterfall", "滝"] ["The last 2.4 seconds as a range of hills. The front is now", "直前の 2.4 秒が山の列になる。手前がいま"] Turn solid::waterfall;
    TERRAIN "terrain" ["Terrain", "地形"] ["Land that rises where the sound is loud", "音の大きい所が盛り上がる土地"] Turn solid::terrain;
    SPHERE "sphere" ["Sphere", "玉"] ["A ball that swells with the bass", "低い音でふくらむ玉"] Turn solid::sphere;
    TORUS "torus" ["Torus", "太い輪"] ["Each slice is one band, as thick as it is loud", "切り口の 1 つが 1 つの帯。大きいほど太い"] Turn solid::torus;
    BLOCKS "blocks" ["Blocks", "街"] ["Pitch runs deep, time runs across", "奥行きが音の高さ、横が時間"] Turn solid::blocks;
    TUNNEL "tunnel" ["Tunnel", "トンネル"] ["Rings of bass flying toward you", "低い音の輪が、奥から飛んでくる"] Turn solid::tunnel;
    HELIX "helix" ["Helix", "らせん"] ["One turn is an octave, so the same notes line up", "1 周が 1 オクターブ。同じ名前の音が縦に並ぶ"] Turn solid::helix;
    SPIKES "spikes" ["Spikes", "とげ"] ["Low in the middle, high at the tips", "まんなかが低い音、先が高い音"] Turn solid::spikes;
    RIPPLE "ripple" ["Rings", "広がる輪"] ["Every low hit spreads as a ring", "低い音のたびに、輪が広がる"] Turn solid::ripple;
    SPEAKER "speaker" ["Speaker", "スピーカー"] ["The cone moves with the bass", "低い音で、まんなかが前後に動く"] Turn solid::speaker;
    RIBBON "ribbon" ["Ribbon", "帯"] ["A twisted band that widens as it gets louder", "ねじれた帯。大きいほど広くなる"] Turn solid::ribbon;
    VORTEX "vortex" ["Vortex", "渦"] ["Now is on top, and the past is drawn down", "上がいま。過去が吸い込まれていく"] Turn solid::vortex;
    SHELL "shell" ["Shell", "巻き貝"] ["Low notes inside, high notes at the mouth", "内側が低い音、口が高い音"] Turn solid::shell;
    LATHE "lathe" ["Lathe", "ろくろ"] ["The spectrum, turned like clay", "周波数の形を、土のように回す"] Turn solid::lathe;
    CAROUSEL "carousel" ["Carousel", "回る帯"] ["The last four seconds, wrapped into a ring", "直前の 4 秒が、1 周の帯になる"] Turn solid::carousel;
    GROOVE "groove" ["Groove", "溝"] ["The outside is now, the inside is five seconds ago", "外側がいま、内側が 5 秒前"] Turn solid::groove;
    LATTICE "lattice" ["Lattice", "格子"] ["Bass in the middle, treble at the corners", "まんなかが低い音、角が高い音"] Turn solid::lattice;
    STRANDS "strands" ["Strands", "二重らせん"] ["Each rung is one band", "段の 1 つが 1 つの帯"] Turn solid::strands;
    SPRING "spring" ["Springs", "ばね"] ["Three springs: high, middle and low", "上から、高い音・中・低い音のばね"] Turn solid::spring;
    GYRO "gyro" ["Gyro", "こま"] ["Three hoops: low, middle and high", "外から、低い音・中・高い音の輪"] Turn solid::gyro;
    CUBE "cube" ["Cube", "箱"] ["Every face shows the last second", "どの面も、直前の 1 秒を見せる"] Turn solid::cube;
    ROOM "room" ["Room", "部屋"] ["Rays bouncing off the walls", "音が壁で跳ね返る"] Turn solid::room;
    DOME "dome" ["Dome", "天井"] ["Six voices circling overhead", "6 つの音が頭の上を回る"] Turn solid::dome;
    ORBIT "orbit" ["Orbit", "軌道"] ["A path that thickens where it was loud", "大きかった所が太く残る道"] Turn solid::orbit;
    TIE "tie" ["Knot", "結び目"] ["One line that never ends", "終わりのない 1 本の線"] Turn solid::tie;
    FADERS "faders" ["Faders", "卓"] ["A desk that rides itself", "ひとりでに動くフェーダー"] Turn solid::faders;
}
shows! { GRAPH GRAPH_MAKES
    BARS "bars" ["Bars", "棒"] ["31 bands, a third of an octave each, with peaks", "31 本。3 分の 1 オクターブずつ。上は少し前の頂点"] Hold graph::bars;
    MIRROR "mirror" ["Mirror", "鏡"] ["The spectrum, opened both ways", "周波数の形を、上下に開く"] Hold graph::mirror;
    WAVE "wave" ["Wave", "止まる波形"] ["Locks to the rise, so it stands still", "立ち上がりにそろえるので、止まって見える"] Hold graph::wave;
    ROLL "roll" ["Stream", "流れる波形"] ["The last 4.6 seconds", "直前の 4.6 秒"] Hold graph::roll;
    RAIN "rain" ["Dots", "点の写真"] ["Time across, pitch up, loudness as size", "横が時間、縦が高さ、丸の大きさが音の大きさ"] Hold graph::rain;
    CONTOURS "contours" ["Contours", "等高線"] ["A map of the last 2.4 seconds", "直前の 2.4 秒の地図"] Hold graph::contours;
    RIVERS "rivers" ["Rivers", "三本の川"] ["High, middle and low, as wide as they are loud", "高い音・中・低い音。大きいほど太い"] Hold graph::rivers;
    SIDES "sides" ["Mid and side", "まんなかと広がり"] ["Up is the middle, down is the width", "上がまんなかの音、下が広がりの音"] Hold graph::sides;
    PHASE "phase" ["Phase", "位相"] ["Up is mono safe, down will cancel, band by band", "高さごとに、上なら安全、下だと打ち消し合う"] Hold graph::phase;
    HABITS "habits" ["Habits", "くせ"] ["Thick where each band spends its time", "高さごとに、長くいた大きさほど太い"] Hold graph::habits;
    SCORE "score" ["Score", "譜面"] ["Which notes rang, over four octaves", "4 オクターブの、鳴った音の名前"] Hold graph::score;
    CHORD "chord" ["Chord", "和音"] ["Twelve notes in fifths. The outline is the chord", "5 度の順に並べた 12 の音。形が和音になる"] Hold graph::chord;
    STRINGS "strings" ["Strings", "弦の列"] ["The string that matches starts to shake", "鳴った高さの弦が震える"] Hold graph::strings;
    CORONA "corona" ["Corona", "光の輪"] ["The spectrum around a circle", "輪のまわりの周波数"] Hold graph::corona;
    BLOOM "bloom" ["Bloom", "種"] ["Bass in the middle, treble at the rim", "まんなかが低い音、外が高い音"] Hold graph::bloom;
    MATRIX "matrix" ["Matrix", "明かり"] ["Eight by eight, falling", "8 × 8 の明かりが落ちていく"] Hold graph::matrix;
    FLOW "flow" ["Flow", "風見"] ["A field of needles", "針の野原"] Hold graph::flow;
    AIR "air" ["Air", "空気"] ["Grains pushed by the pressure of the wave", "波の圧力で、粒が寄ったり離れたりする"] Hold graph::air;
    BEATS "beats" ["Beats", "干渉"] ["Two sources meeting in water", "2 つの音が、水の上で重なる"] Hold graph::beats;
    MOIRE "moire" ["Moire", "縞"] ["Two sets of rings, pulled apart by the bass", "2 組の輪が、低い音でずれる"] Hold graph::moire;
    SWING "swing" ["Swing", "振り子"] ["They fall in step, and out again", "そろっては、また崩れる"] Hold graph::swing;
    DRIFT "drift" ["Drift", "歯車"] ["One line, eight turns", "8 周する 1 本の線"] Hold graph::drift;
    MOON "moon" ["Moon", "月"] ["The bright side turns", "明るい側が回る"] Hold graph::moon;
}
