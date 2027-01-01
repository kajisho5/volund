// The words on the page. English is in index.html; here are Japanese, and the lists that both languages share. build.js puts them into the two pages
const JA={
nav1:'プラグイン',nav2:'部品',nav3:'しくみ',nav5:'シンセ',next:'次の曲',lower:'低く',higher:'高く',keys:'鍵をクリックするか、パソコンの文字キーで弾けます。',
y1:'弾いてみる',y2:'シンセは 6 台。どれも、設定ファイル 1 つと、短い Rust のファイル 1 つです。それぞれに、音で動く専用の絵があります。絵にも触れます。',nav4:'始める',reset:'戻す',menu:'メニュー',shut:'閉じる',resetall:'全部戻す',copy:'コピー',
h1:'ファイル 2 つで、オーディオプラグイン',
lead:'VOLUND（ヴォルンド）は、Rust で書いたフレームワークです。つまみを 1 つ目に並べ、音の処理を 2 つ目に書く。窓と CLAP・VST3・AU のプラグインができて、検査まで終わります。',
w1:'はじまりは、<br>1 本の線',w2:'この 5 曲が、ページを動かします。録音は 1 つもありません。選んだ曲を、聴いている今、計算しています。',
k1:'曲げれば、<br>つまみになる',k2:'輪を横に引いて、回してみてください。本物のプラグインの Drive で、曲はその中を通っています。',
p1:'プラグインと、そのファイル 2 つ',
p2:'First Blade を、このページの中で動かしています。Rust のコードも窓も本物です。Tone を回してみてください。コードの中の、引用符の付いた言葉を押すと、窓が変わります。',
m1:'揺らせば、<br>ミキサーになる',m2:'丸を上下に引くと、その音が大きく、小さくなります。',
q1:'部品は 217 種類。<br>画像は、1 枚もない',
q2:'ここから下の部品は、どれも VOLUND のもの。Rust のコードが、画面の大きさに合わせて描いています。いま volund.toml の 1 語で選べる見た目は、つまみ用が 27 種類、メーター用が 100 種類、ボタン用が 13 種類。残りは描けていますが、プラグインから使う方法がまだありません。',
q3:'どれでも、つかめる',q4:'これは、曲を聴いている',
ink1:'インクを、落とす',ink2:'2 万粒のインクが、沈みながらほどけます。低い音が落とし、押しても落ちます。',
sun1:'光を、通す',sun2:'水面の波で曲がった光が、底に集まります。水面に触れられます。',
dust1:'一万の粒を、揺らす',dust2:'低い音で散って、次の形に集まります。',
r1:'あなたのコードの、まわりで起きること',r2:'書くのは、音だけ。残りは VOLUND が、32 サンプルごとに受け持ちます。',
f1:'2 つのファイルから、検査ずみのプラグインまで',f1p:'形式ごとのコードは書きません。1 つのコマンドで、Windows・macOS・Linux 用を全部作ります。',
f2:'曲が鳴っている間',f2p:'DAW とのやりとり、つまみのなめらかな動き、設定の保存、バイパスは、VOLUND が受け持ちます。2 回目に鳴らす所は、覚えておいた音を返せます。',
f3:'何も変わらなければ、仕事を減らす',f3p:'32 サンプルごとに、安全でいちばん短い道を通ります。3 つの道のどれを通っても、音は 1 ビットも違いません。',
c1:'間違いは、使う人より<br>先に見つける',
c2:'できあがったプラグインに、51 項目の検査をかけます。下は、First Blade に 1 行足して、ブロックの頭でフィルターを消すようにしたもの。DAW のバッファの長さで音が変わってしまいます。VOLUND は、こう答えました。',
d1:'いまの状態',d2:'VOLUND は開発中です。リリースはまだありません。',d3:'できること',d4:'まだのこと',
s1:'最初の 1 つを作る',s2:'Rust 1.91 以上が要ります。ほかのライブラリは使いません。',
l1:'人と AI のための説明書',l2:'音の部品 36 個',l3:'仕様書',z1:'Apache License 2.0 のオープンソースです。'};
const TERM=[
`<span class="c">$</span> volund temper --quick
<span class="bad">error S01:</span> <b>The sound depends on the block length</b>
  found: CLAP, VST3: difference -23.4 dBFS (1 and 7 samples, default settings, at 0.264 s)
  expected: below -120 dBFS
…`,
`<span class="c">$</span> volund temper --quick --lang ja
<span class="bad">エラー S01:</span> <b>ブロックの長さで音が変わる</b>
  見つかった値: CLAP・VST3: 差 -23.4 dBFS（1 と 7 サンプル、初期設定、0.264 秒の所）
  正しい値: -120 dBFS 未満
…`];
const DOES=[
['CLAP, VST3 and AU from the same code','同じコードから CLAP・VST3・AU'],
['Builds for Windows, macOS and Linux on one Linux PC','Linux の PC 1 台で、Windows・macOS・Linux 用を作る'],
['The same sound on every OS and CPU, down to the last bit','どの OS・CPU でも、1 ビットも違わない音'],
['A stop when an update would change the sound of existing songs','更新で前の曲の音が変わるときは、止めて知らせる'],
['18 project templates and 36 DSP parts, from filters to a synth','ひな形 18 種類と、フィルターからシンセまで音の部品 36 個'],
['Presets you can save in one DAW and open in another','DAW が変わっても開ける、音色の保存（プリセット）'],
['The sound in C, C++ or Zig, if you prefer','音の処理は、C・C++・Zig でも書ける'],
['Programs that run without a DAW','DAW なしで動くプログラムも作れる'],
['Played in a DAW: Ardour on Linux. AU passes Apple’s own check','DAW で鳴らして確かめた：Linux の Ardour。AU は Apple 公式の検査に合格']],
NOT=[
['A real DAW on Windows or macOS. Nobody has tried it there yet','Windows と macOS の本物の DAW。まだ誰も試していません'],
['AAX','AAX'],
['Swapping your code while the DAW keeps playing','DAW を鳴らしたまま、コードを差し替える'],
['A window you lay out yourself','自分で並べる窓'],
['A switch that removes the added latency while recording','録音中に、足された遅延をなくすスイッチ'],
['Signing, installers and updates','署名、インストーラー、更新']];
const COMMANDS=[
`cargo install --git https://github.com/kajisho5/volund

volund new first-blade
cd first-blade
volund forge --install
volund temper --quick`,
`cargo install --git https://github.com/kajisho5/volund

volund new first-blade --lang ja
cd first-blade
volund forge --install --lang ja
volund temper --quick --lang ja`];
const PLACES=[['songs','Songs','曲'],['bend','The knob','つまみ'],['plugin','The plugin','プラグイン'],['mixer','The mixer','ミキサー'],['synths','Synths','シンセ'],['parts','Parts','部品'],['ink','Ink and light','インクと光'],['inside','Inside','しくみ'],['check','Checks','検査'],['today','Where it stands','いまの状態'],['start','Get started','始める']];
const SAYS={
play:['Play','再生'],stop:['Stop','止める'],dark:['Dark','ダーク'],light:['Light','ライト'],copied:['Copied','コピーした'],
knobs:['Kick','キック','Clap','クラップ','Bass','ベース','Pad','パッド'],
nosound:['This browser would not play the sound. Try again, or open the page in a current Safari or Chrome.','このブラウザでは音を出せませんでした。もう一度押すか、新しい Safari か Chrome で開いてください。'],
noplugin:['The plugin could not start in this browser. Reload the page to try again.','このブラウザでは、プラグインを動かせませんでした。読み込み直してください。'],
phrase:['Play a phrase','フレーズを聴く'],hush:['Stop','止める'],synth:['Tab moves between the controls, the arrow keys turn them','Tab で移り、矢印キーで回せます'],board:['Keyboard. Play it with the letter keys A to L, W to P','鍵盤。A〜L と W〜P の文字キーで弾けます'],
part:['Drag to change it','引くと動きます']};
