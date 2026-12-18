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
#if PV_EXR
    ivec2 edge=ivec2(HOOKED_size)-1;
    ivec2 p=clamp(ivec2(HOOKED_pos*HOOKED_size),ivec2(0),edge);
    vec4 src=texelFetch(HOOKED_raw,p,0);
    // A depth pass may contain infinities. Stop invalid samples before
    // matrix multiplication (0 * Inf is NaN) and the resize filter.
    bvec4 bad=greaterThanEqual(floatBitsToUint(abs(src)),uvec4(0x7f800000u));
    if (any(bad)) {
        // Replace only the non-finite components in the display copy.
        vec4 above=texelFetch(HOOKED_raw,max(p-ivec2(0,1),ivec2(0)),0);
        vec4 below=texelFetch(HOOKED_raw,min(p+ivec2(0,1),edge),0);
        vec4 avg=0.5*(above+below);
        bvec4 valid=lessThan(floatBitsToUint(abs(avg)),uvec4(0x7f800000u));
        vec4 fallback=mix(vec4(0.0),vec4(65504.0),equal(floatBitsToUint(src),uvec4(0x7f800000u)));
        src=mix(src,mix(fallback,avg,valid),bad);
    }
#else
    vec4 src=HOOKED_tex(HOOKED_pos);
#endif
    float a=clamp(src.a,0.0,1.0);
    vec3 bg=PV_BACKGROUND;
    vec3 fg=PV_LINEAR ? src.rgb : pv_decode(src.rgb/max(1e-7,a))*a;
    vec3 result=(PV_SCENE * fg)*PV_GAIN+pv_decode(bg)*(1.0-a);
#if PV_EXR
    result=clamp(result,0.0,65504.0);
#endif
    return vec4(PV_LINEAR ? result : pv_encode(result),1.0);
}
