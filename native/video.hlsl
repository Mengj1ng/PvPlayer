// SPDX-License-Identifier: AGPL-3.0-or-later
// PvPlayer output RGB -> linear Rec.709 scRGB, 1.0 = 80 cd/m2.
// Apply the *output* transfer exactly once. SDR reference white = 100 nits.
Texture2D<float4> encoded : register(t0);
RWTexture2D<float4> linearFrame : register(u0);
cbuffer Source : register(b0) {uint trc; uint wide; uint w; uint h;}
float3 decode(float3 v) {
    if (trc==1) {
        float3 p=pow(abs(v),32.0/2523.0);
        return 125.0*pow(abs(max(p-3424.0/4096.0,0)/(2413.0/128.0-2392.0/128.0*p)),16384.0/2610.0);
    }
    if (trc==2) {
        // BT.2100 HLG, reference 1000-nit system, gamma 1.2.
        float3 e=lerp(v*v/3.0,(exp((v-0.55991073)/0.17883277)+0.28466892)/12.0,step(0.5,v));
        float y=dot(e,wide ? float3(.2627,.6780,.0593):float3(.2126,.7152,.0722));
        return 12.5 * e*pow(y,.2);
    }
    if (trc==3) return 1.25*lerp(v/12.92,pow(abs((v+.055)/1.055),2.4),step(.04045,v));
    if (trc==4) return 1.25*pow(abs(v),2.2);
    if (trc==5) return 1.25*v;
    return 1.25*pow(abs(v),2.4);
}
[numthreads(8,8,1)]
void main(uint3 id:SV_DispatchThreadID){
    if(id.x>=w || id.y>=h) return;
    float3 c=decode(encoded.Load(int3(id.xy,0)).rgb);
    if(wide) c=mul(float3x3(
        1.660491,-0.587641,-0.072850,
        -0.124550,1.132900,-0.008349,
        -0.018151,-0.100579,1.118730),c);
    linearFrame[id.xy]=float4(c,1);
}
