//!HOOK MAIN
//!BIND HOOKED
//!DESC PvPlayer / linear-light matte
//!COMPONENTS 4
vec3 pv_decode(vec3 c) {
    return mix(c/12.92, pow(max((c+0.055)/1.055,vec3(0.0)),vec3(2.4)),greaterThan(c,vec3(0.04045)));
}
vec3 pv_encode(vec3 c) {
    return mix(12.92*c,1.055*pow(max(c,vec3(0.0)),vec3(1.0/2.4))-0.055,greaterThan(c,vec3(0.0031308)));
}
vec4 hook() {
    // libplacebo presents premultiplied color at MAIN.
    vec4 src=HOOKED_tex(HOOKED_pos);
    float a=clamp(src.a,0.0,1.0);
    vec3 bg=PV_BACKGROUND;
    vec3 fg=PV_LINEAR ? src.rgb : pv_decode(src.rgb/max(1e-7,a))*a;
    vec3 result=(PV_SCENE * fg)*PV_GAIN+pv_decode(bg)*(1.0-a);
    return vec4(PV_LINEAR ? result : pv_encode(result),1.0);
}
