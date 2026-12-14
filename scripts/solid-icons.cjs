// PvPlayer solid adaptations of GPUI Kit's Lucide assets.
// Closed contours use even-odd fill. Open marks become rounded silhouettes,
// never hairline pens. Negative spaces are transparent in every theme.
const svgpath = require("svgpath");
const rect = (x,y,w,h,r=Math.min(w,h)/2) =>
    `M${x+r} ${y}h${w-2*r}a${r} ${r} 0 0 1 ${r} ${r}v${h-2*r}a${r} ${r} 0 0 1 ${-r} ${r}h${2*r-w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2*r-h}a${r} ${r} 0 0 1 ${r} ${-r}Z`;
const circle = (x,y,r) => `M${x-r} ${y}a${r} ${r} 0 1 1 ${r*2} 0a${r} ${r} 0 1 1 ${-r*2} 0Z`;
const rotate = (d,angle) => svgpath(d).rotate(angle,12,12).toString();
const four = d => [0,90,180,270].map(angle=>rotate(d,angle));
const scale = (d,n) => svgpath(d).translate(-12,-12).scale(n).translate(12,12).toString();
const cross = (x,y,n) => svgpath("M10.6 5.4a1.4 1.4 0 0 1 2.8 0v5.2h5.2a1.4 1.4 0 0 1 0 2.8h-5.2v5.2a1.4 1.4 0 0 1-2.8 0v-5.2H5.4a1.4 1.4 0 0 1 0-2.8h5.2Z")
    .rotate(45,12,12).translate(-12,-12).scale(n).translate(x,y).toString();
const arrow = "M6.3 8.2h11.4q2 0 .8 1.7l-5.4 6.4q-1.1 1.3-2.2 0L5.5 9.9Q4.3 8.2 6.3 8.2Z";
const turn = "M15.6 4.6V2.9q0-1.7 1.5-.8l4.8 3.1q1.2.8 0 1.6l-4.8 3.1q-1.5.9-1.5-.8V7.3H7A2.7 2.7 0 0 0 4.3 10v.6a1.35 1.35 0 1 1-2.7 0V10A5.4 5.4 0 0 1 7 4.6Z";
const mark = "M9 7.7q0-1.2 1.1-.6l7 4.2q1.1.7 0 1.4l-7 4.2q-1.1.6-1.1-.6Z";
const solid = (key, parts) => {
    const [a,b] = parts;
    switch (key) {
    case "play": case "pause": case "rewind": case "fast-forward":
    case "folder": case "zap": case "square": case "blend":
        return parts;
    case "step-back": return [a,rect(19.4,3.5,3.1,17)];
    case "step-forward": return [a,rect(1.5,3.5,3.1,17)];
    case "repeat-1": return [turn,rotate(turn,180),"M10 10a1 1 0 0 1 1-1h1.3a1 1 0 0 1 1 1v4a1.1 1.1 0 0 1-2.2 0v-3H11a1 1 0 0 1-1-1Z"];
    case "volume-2": return [scale(a,1.08),
        "M14.1 9.6a1.2 1.2 0 0 1 1.9-1.5 6.4 6.4 0 0 1 0 7.8 1.2 1.2 0 0 1-1.9-1.5 4 4 0 0 0 0-4.8Z",
        "M18.1 6.6a1.22 1.22 0 0 1 1.8-1.65 10.4 10.4 0 0 1 0 14.1 1.22 1.22 0 0 1-1.8-1.65 8 8 0 0 0 0-10.8Z"];
    case "volume-x": return [scale(a,1.08),cross(18.2,12,.74)];
    case "folder-open": return [
        "M2 17V5a2 2 0 0 1 2-2h4q1 0 1.8 1l1.5 1.8H19q2 0 2 2H8q-2 0-3 2Z",
        "M3 20l4-9q.5-1 2-1h12q2 0 1.4 2l-2.3 6.6Q19.6 20 18 20Z"];
    case "settings": return [a,circle(12,12,3.9)];
    case "list": return [5,12,19].flatMap(y=>[circle(3,y,1.8),rect(7,y-1.4,15.5,2.8)]);
    case "info": return [a,circle(12,7.3,1.55),rect(10.65,10.5,2.7,7.5)];
    case "maximize": return four("M2 9V4.7A2.7 2.7 0 0 1 4.7 2H9a1.4 1.4 0 0 1 0 2.8H5.6a.8.8 0 0 0-.8.8V9A1.4 1.4 0 0 1 2 9Z");
    case "minimize": return four("M3 7.4h3.6a.8.8 0 0 0 .8-.8V3a1.4 1.4 0 0 1 2.8 0v5.2a2 2 0 0 1-2 2H3a1.4 1.4 0 0 1 0-2.8Z");
    case "chevron-down": return [arrow];
    case "chevron-right": return [rotate(arrow,-90)];
    case "check": return ["M2.8 13.1a1.5 1.5 0 0 1 2.2-2.2l4 4L19 5a1.5 1.5 0 0 1 2.2 2.2l-11.1 11a1.5 1.5 0 0 1-2.2 0Z"];
    case "x": return [cross(12,12,1.26)];
    case "minus": return [rect(4,10.75,16,2.5)];
    case "copy": return [a,"M2 14V4q0-2 2-2h10q2 0 2 2v1.6H7.6q-2 0-2 2V16H4q-2 0-2-2Z"];
    case "pin": return [b,"M10.65 17h2.7l-.7 5q-.65 1.6-1.3 0Z"];
    case "monitor": return [a,"M10 17h4v2.5h3a1.25 1.25 0 0 1 0 2.5H7a1.25 1.25 0 0 1 0-2.5h3Z"];
    case "circle-play": return [b,mark];
    case "square-play": return [a,mark];
    case "clock": return [a,"M10.8 6.5a1.2 1.2 0 0 1 2.4 0v4.8l3.6 2.1a1.2 1.2 0 0 1-1.2 2.1l-4.2-2.4q-.6-.4-.6-1.1Z"];
    case "type": return ["M3 5q0-1.5 1.5-1.5h15Q21 3.5 21 5v3a1.3 1.3 0 0 1-2.6 0V6.5h-4.8V18h2a1.4 1.4 0 0 1 0 2.8H8.4a1.4 1.4 0 0 1 0-2.8h2V6.5H5.6V8A1.3 1.3 0 0 1 3 8Z"];
    case "list-filter": return [rect(1.5,3.5,21,3),rect(5,10.5,14,3),rect(8.5,17.5,7,3)];
    case "video": return [rect(1.5,5,13.5,14,2.5),"M17 9l4.1-2.5q1.4-.8 1.4.8v9.4q0 1.6-1.4.8L17 15Z"];
    case "sliders-vertical": return [[5,14],[12,8],[19,16]].flatMap(([x,y])=>[rect(x-1.1,2,2.2,y-5),rect(x-2.8,y-1.7,5.6,3.4),rect(x-1.1,y+2.9,2.2,19.1-y)]);
    case "crosshair": return [a,circle(12,12,6.3),circle(12,12,2.7)];
    case "circle-question-mark": return [a,"M8.2 9a3.95 3.95 0 1 1 6.4 3.1q-1.25.9-1.5 1.7a1.2 1.2 0 0 1-2.4-.2q0-1.7 2.3-3.3A1.52 1.52 0 1 0 10.6 9 1.2 1.2 0 1 1 8.2 9Z",circle(12,17.3,1.4)];
    case "power": return [rect(10.5,1.5,3,11.5),"M5.1 5.9a1.4 1.4 0 0 1 2 2 7 7 0 1 0 9.8 0 1.4 1.4 0 0 1 2-2 9.8 9.8 0 1 1-13.8 0Z"];
    case "circle-x": return [a,cross(12,12,.85)];
    case "move-horizontal": return ["M1 12q0-.6.7-1.3l4.7-4.1Q8 5.2 8 7.4v3.1h8V7.4q0-2.2 1.6-.8l4.7 4.1q1.4 1.3 0 2.6l-4.7 4.1q-1.6 1.4-1.6-.8v-3.1H8v3.1q0 2.2-1.6.8l-4.7-4.1Q1 12.6 1 12Z"];
    case "expand": return four("M2 3q0-1 1-1h6q2 0 .6 1.4L7.4 5.6l3.1 3.1a1.3 1.3 0 1 1-1.8 1.8L5.6 7.4 3.4 9.6Q2 11 2 9Z");
    case "eye": return [scale(a,1.08),circle(12,12,4.8),circle(12,12,2.45)];
    case "pencil": return [a];
    case "layers": {
        const layer="M2 11.5q0-1 1-.5l9 4 9-4q1-.5 1 .5v1q0 .8-.9 1.2l-8.1 3.7q-1 .5-2 0l-8.1-3.7Q2 13.3 2 12.5Z";
        return [a,layer,svgpath(layer).translate(0,5).toString()];
    }
    case "image": return [a,b,"M5 18l4-4 2 2 5-6 3 3v5q0 1-1 1H6q-1 0-1-1Z"];
    case "eraser": return ["M7 21l-5-5q-1.2-1.2 0-2.4l11-11q1.2-1.2 2.4 0l6 6q1.2 1.2 0 2.4l-8.6 8.6H21a1.2 1.2 0 0 1 0 2.4H9q-1 0-2-1Z","M4.5 14.6l2.8-2.8 5 5-2.8 2.8Z"];
    case "chart-no-axes-combined": return [rect(2,12,4.6,10,1.25),rect(9.7,7.5,4.6,14.5,1.25),rect(17.4,2,4.6,20,1.25)];
    case "audio-lines": return [7,15,21,10,17,7].map((h,i)=>rect(.7+i*4,12-h/2,2.6,h));
    case "panel-top-close": return [a,rect(5,7.4,14,2),"M7.8 15.7l3.2-3.2q1-1 2 0l3.2 3.2a1.15 1.15 0 0 1-1.6 1.6L12 14.8l-2.6 2.5a1.15 1.15 0 0 1-1.6-1.6Z"];
    default: throw Error("Missing solid variant of "+key);
    }
};
module.exports = solid;
