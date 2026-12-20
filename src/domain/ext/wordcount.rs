use crate::core::model::{FileInfo, MetricValue};
use crate::domain::ext::{Extension, ExtensionArtifact};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Default)]
pub struct WordCount;

impl Extension for WordCount {
    fn name(&self) -> &str {
        "wordcount"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInfo) {
        let counts = counts(file);
        file.extra.insert(
            "wordCount".to_owned(),
            MetricValue::Text(json_object(&counts)),
        );
    }

    fn cross_file(&self, files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        let mut result = BTreeMap::<String, usize>::new();
        for file in files.iter() {
            for (word, count) in counts(file) {
                *result.entry(word).or_insert(0) += count;
            }
        }
        let mut tags: Vec<(&String, usize)> =
            result.iter().map(|(word, count)| (word, *count)).collect();
        tags.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
        let mut html = String::from(HTML_PREFIX);
        html.push_str(TAG_CLOUD_JAVASCRIPT);
        html.push_str(HTML_MIDDLE);
        for (word, count) in tags.into_iter().take(400) {
            let _ = writeln!(
                html,
                "                                        [\"{}\", {}],",
                html_tag(word),
                count
            );
        }
        html.push_str(HTML_SUFFIX);
        Some(ExtensionArtifact::FileOutput {
            extension: "wordcount".to_owned(),
            path: PathBuf::from("codecloud.html"),
            content: html,
        })
    }
}

fn counts(file: &FileInfo) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::new();
    for token in &file.tokens {
        let text = token.text.as_str();
        if text.is_empty() || matches!(text.chars().next(), Some('"' | '\'' | '#')) || ignored(text)
        {
            continue;
        }
        *result.entry(text.to_owned()).or_insert(0) += 1;
    }
    result
}

fn ignored(text: &str) -> bool {
    matches!(
        text,
        "(" | ")"
            | "{"
            | "}"
            | ";"
            | ","
            | "\n"
            | "~"
            | "static_cast"
            | "&&"
            | "#pragma"
            | "!"
            | "virtual"
            | "++"
            | "operator"
            | "-"
            | "private"
            | "else"
            | "+"
            | "!="
            | "?"
            | "?."
            | "??"
            | "/"
            | ">="
            | "<="
            | "|="
            | "&="
            | "-="
            | "/="
            | "*="
            | "static"
            | "inline"
            | "]"
            | "=="
            | "+="
            | "["
            | "|"
            | "||"
            | "public"
            | "struct"
            | "typedef"
            | "class"
            | "<<"
            | "#endif"
            | "#if"
            | "if"
            | "for"
            | "case"
            | "break"
            | "namespace"
            | ":"
            | "->"
            | "return"
            | "void"
            | "*"
            | "#include"
            | "="
            | "const"
            | "<"
            | ">"
            | "&"
            | "\\"
            | "\\\\\\"
            | "\\\n"
            | "."
            | "::"
            | "def"
            | "self"
            | "in"
            | "is"
            | "import"
            | "from"
            | "do"
            | "new"
            | "require"
            | "@"
            | "end"
    )
}

fn json_object(counts: &BTreeMap<String, usize>) -> String {
    let mut result = String::from("{");
    for (index, (word, count)) in counts.iter().enumerate() {
        if index != 0 {
            result.push(',');
        }
        let _ = write!(result, "{}:{}", json_string(word), count);
    }
    result.push('}');
    result
}

fn json_string(text: &str) -> String {
    let mut result = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            character if character.is_ascii() && !character.is_control() => result.push(character),
            character => {
                let code = character as u32;
                if code <= 0xffff {
                    let _ = write!(result, "\\u{code:04x}");
                } else {
                    let value = code - 0x10000;
                    let high = 0xd800 + (value >> 10);
                    let low = 0xdc00 + (value & 0x3ff);
                    let _ = write!(result, "\\u{high:04x}\\u{low:04x}");
                }
            }
        }
    }
    result.push('"');
    result
}

fn html_tag(text: &str) -> String {
    text.replace('"', "\\\"")
        .replace('\'', "\\\\'")
        .replace('\\', "\\\\")
}

const HTML_PREFIX: &str = r##"
<html>
    <head>
        <meta name="viewport" content="width=device-width,
            initial-scale=1.0,maximum-scale=1.0" />
        <style type="text/css">
            canvas {
                border: 1px solid black;
                width: 700px;
                height: 700px;
            }
        </style>
        <script type="text/javascript">
        "##;

const HTML_MIDDLE: &str = r##"
        </script>
        <script type="application/javascript">
            function draw() {
                var canvas = document.getElementById("canvas");
                    if (canvas.getContext) {
                        var ctx = canvas.getContext("2d");
                        // scale 2x
                        if(window.devicePixelRatio == 2) {
                            canvas.setAttribute('width', canvas.width * 2);
                            canvas.setAttribute('height', canvas.height * 2);
                        }
                        var tagCloud = new TagCloud(canvas.width,
                            canvas.height, ctx);
                        tagCloud.render(['"##;

const HTML_SUFFIX: &str = r##"
                                    ]);
                                }
                        }
                    </script>
                </head>
                <body onload="draw();">
                    <canvas id="canvas" width="700" height="700"></canvas>
                </body>
            </html>"##;

const TAG_CLOUD_JAVASCRIPT: &str = r##"

function TagCloud(w, h, context) {
    "use strict";
    this.ctx = context;
    this.canvasWidth = w;
    this.canvasHeight = h;
    this.fontSize = this.canvasHeight / 3;
    this.shape = "rectangle";
}

TagCloud.prototype.setShape = function () {
    this.shape = "circle";
};

TagCloud.prototype.render = function (tags) {
    this.ctx.textBaseline = "top";
    tags.forEach(function (tag) {
        this.placeTag(tag[0]);
    }, this);
};

TagCloud.prototype.placeTag = function (tag) {
    var placement;
    while (!(placement = this._getNonOverlappingPlaceWithBestSize(
            this.fontSize, tag)))
        this.fontSize *= 0.9;

    this.ctx.fillStyle = this._getRandomColor();
    this.ctx.fillText(tag, placement.x, placement.y);
};

TagCloud.prototype._getNonOverlappingPlaceWithBestSize =
    function (fontSize, tag) {
    this.ctx.font = "" + fontSize + "pt " + "Arial";
    var lineHeight=this.getLineHeight(fontSize);
    var tagWidth = this.ctx.measureText(tag).width;

    var base = new BasePlacement(
        (this.canvasWidth - tagWidth) * Math.random(),
        (this.canvasHeight - lineHeight) * Math.random(),
        lineHeight
        );

    var placement;
    /* jshint ignore:start */
    while (placement = base.nextPlaceToTry()) {
        if (this._isPlaceEmpty(placement, tagWidth, lineHeight))
            break;
    }
    /* jshint ignore:end */
    return placement;
};

TagCloud.prototype.getLineHeight = function (fontSize) {
    return this.ctx.measureText('M').width * 1.2;
}

TagCloud.prototype._getRandomColor = function (){
    var colors = ["aqua", "black", "blue", "fuchsia", "gray", "green",
                  "lime", "maroon", "navy", "olive", "orange", "purple",
                  "red", "silver", "teal"];
    return colors[Math.floor(colors.length * Math.random())];
};

TagCloud.prototype._isPlaceEmpty = function (placement, width, height) {
    if (placement.x < 0 || placement.y < 0 || placement.x + width >
         this.canvasWidth || placement.y + height > this.canvasHeight)
        return false;

    var pix = this.ctx.getImageData(
                placement.x, placement.y, width, height).data;

    for (var i = 0, n = pix.length; i < n; i += 4)
        if (pix[i+3])
                return false;

    return [[placement.x, placement.y],
            [placement.x + width, placement.y],
            [placement.x, placement.y + height],
            [placement.x + width, placement.y + height]].every(
                function(pos) {
                    var a = this.canvasWidth / 2;
                    var b = this.canvasHeight / 2;
                    var X = pos[0] - a;
                    var Y = pos[1] - b;
                    return (X * X / a / a + Y * Y / b / b < 1);
                }, this);
};

TagCloud.prototype.getCoverage = function () {
    var pix = this.ctx.getImageData(
                0, 0, this.canvasWidth, this.canvasHeight).data;
    var pixCount = 0;
    for (var i = 0, n = pix.length; i < n; i += 4) {
        if (pix[i+3])
            pixCount++;
    }
    return pixCount * 100 / this.canvasWidth / this.canvasHeight;
};

function BasePlacement(x, y, h) {
    var baseX = x,
        baseY = y,
        scale = h,
        tryNumber = 0;

    this.nextPlaceToTry = function() {
        if (tryNumber < this._spiralOffsets.length)
            return {
                x : baseX + this._spiralOffsets[tryNumber][0] * scale,
                y : baseY + this._spiralOffsets[tryNumber++][1] * scale
            };
    };
}

function generateSpiralOffsets() {
    var spiralOffsets = [];
    var radius = 0;
    var dr = 0.2;
    for (var i = 0; radius < 40; i+=0.4, radius += dr) {
        spiralOffsets.push([
                   radius * Math.sin(i),
                   radius * Math.cos(i)
                ]);
    }
    return spiralOffsets;
}

BasePlacement.prototype._spiralOffsets = generateSpiralOffsets();

    "##;
