#include "../../../locale.h"
#include "scope/VectorScope.h"
#include "scope/ChromaMath.h"
#include "util/UiReset.h"
#include <algorithm>
#include <cmath>

// Rec.709 OETF (sign/range preserving) — mirrors the compute shader.
static double OETF709(double x) {
    double a = std::fabs(x);
    double v = (a < 0.018) ? (4.5 * a) : (1.0993 * std::pow(a, 0.45) - 0.0993);
    return (x < 0 ? -v : v);
}

// Per-channel encode matching chroma_cs: PQ (absolute nits, sign preserving)
// or Rec.709 gamma normalized to SDR white.
static double Encode(double x, double sdrNorm, int usePQ) {
    if (usePQ==2) return std::pow(std::clamp(x/sdrNorm,0.,1.),1./2.4);
    if (usePQ) {
        double v = pq::LinearToPQ(std::fabs(x));
        return (x < 0 ? -v : v);
    }
    return OETF709(x / std::max(sdrNorm, 1e-4));
}

// scRGB (with given SDR-white) -> Y'CbCr plot point [0,1]^2, matching chroma_cs.
static ImVec2 ScrgbToPlot(double r, double g, double b, double sdrNorm, int usePQ, float scale) {
    double rp = Encode(r, sdrNorm, usePQ), gp = Encode(g, sdrNorm, usePQ), bp = Encode(b, sdrNorm, usePQ);
    double cb, cr; chroma::Rec709YCbCr(rp, gp, bp, cb, cr);
    return ImVec2((float)(0.5 + cb * scale), (float)(0.5 - cr * scale));
}

void VectorScope::DrawOverlay(ImDrawList* dl, const ScopeFrame& f, Settings& s) {
    const ImVec2 g0 = f.graphP0, g1 = f.graphP1;
    const float W = g1.x - g0.x, H = g1.y - g0.y;
    auto P = [&](ImVec2 p) {
        return ImVec2(g0.x + (p.x - f.panX) * f.zoom * W, g0.y + (p.y - f.panY) * f.zoom * H);
    };
    const ImU32 col = ImGui::GetColorU32(ImVec4(s.graticuleColor.x, s.graticuleColor.y, s.graticuleColor.z, s.graticuleOpacity));
    const ImU32 colText = ImGui::GetColorU32(ImVec4(0.62f, 0.68f, 0.78f, 0.55f));
    dl->PushClipRect(g0, g1, true);

    ImVec2 c = P(ImVec2(0.5f, 0.5f));
    float radius = std::min(W, H) * 0.5f * f.zoom;
    dl->AddCircle(c, radius, col, 180, 1.0f);
    for(int k=0;k<120;k++) {
        float a=k*6.283185307f/120, length=(k%5==0 ? 7.f : 3.f)*ImGui::GetFontSize()/13;
        auto ray=[&](float r){return ImVec2(c.x+cosf(a)*r,c.y+sinf(a)*r);};
        dl->AddLine(ray(radius-length),ray(radius),col);
    }
    dl->AddLine(ImVec2(c.x - radius, c.y), ImVec2(c.x + radius, c.y), col, 1.0f);
    dl->AddLine(ImVec2(c.x, c.y - radius), ImVec2(c.x, c.y + radius), col, 1.0f);

    // Exact Rec.709 color-bar targets (Cb,Cr from the standard matrix): labelled
    // brackets at 75% amplitude (where 75% bars land), smaller ones at 100%.
    // Amplitudes are positions in Cb/Cr space, so they hold for both encodings —
    // what changes with the encoding is which signal reaches them.
    struct T { double rp, gp, bp; const char* n; ImU32 c; };
    const T prim[] = {
        { 1, 0, 0, "R", IM_COL32(255,90,90,255) },
        { 1, 1, 0, "Yl", IM_COL32(230,230,90,255) },
        { 0, 1, 0, "G", IM_COL32(90,230,90,255) },
        { 0, 1, 1, "Cy", IM_COL32(90,230,230,255) },
        { 0, 0, 1, "B", IM_COL32(120,150,255,255) },
        { 1, 0, 1, "Mg", IM_COL32(230,120,230,255) },
    };
    for (auto& t : prim) {
        double cb, cr; chroma::Rec709YCbCr(t.rp, t.gp, t.bp, cb, cr);
        for (double sat : { 0.75, 1.0 }) {
            ImVec2 p = P(ImVec2((float)(0.5 + cb * sat * s.vectorScale), (float)(0.5 - cr * sat * s.vectorScale)));
            if(sat==1.0 && W<360) continue;
            float b=(sat==0.75 ? .43f : .22f)*ImGui::GetFontSize();
            for(float x : {-1.f,1.f}) for(float y : {-1.f,1.f}){
                ImVec2 q(p.x+b*x,p.y+b*y);
                dl->AddLine(q,ImVec2(q.x-.62f*b*x,q.y),colText);
                dl->AddLine(q,ImVec2(q.x,q.y-.62f*b*y),colText);
            }
            if(sat==0.75) dl->AddText(ImVec2(p.x+b+3,p.y-ImGui::GetFontSize()*.5f),colText,t.n);
        }
    }
    // PQ mode: dots where 100% SDR primaries land at the current SDR-white level
    // (well inside the fixed targets — orientation aid, nonstandard).
    if (s.vectorPQ() && s.vectorSdrMarkers) {
        const double sdrNorm = f.sdrWhiteNits / 80.0;
        for (auto& t : prim) {
            ImVec2 p = P(ScrgbToPlot(t.rp * sdrNorm, t.gp * sdrNorm, t.bp * sdrNorm, 1.0, true, s.vectorScale));
            dl->AddCircleFilled(p, 2.0f, (t.c & 0x00FFFFFF) | 0xA0000000);
        }
    }

    // Skin-tone / I-line at a configurable angle (math convention, Y up).
    if (s.vectorShowSkin) {
        double a = s.vectorSkinAngleDeg * 3.14159265358979 / 180.0;
        ImVec2 e = ImVec2(c.x + (float)std::cos(a) * radius, c.y - (float)std::sin(a) * radius);
        dl->AddLine(c, e, IM_COL32(255, 190, 150, 220), 1.4f);
    }

    // Hover probe point.
    if (s.showHoverProbe && f.probeValid) {
        ImVec2 p = P(ScrgbToPlot(f.probeRGB[0], f.probeRGB[1], f.probeRGB[2], f.sdrWhiteNits / 80.0, s.vectorEncoding(), s.vectorScale));
        dl->AddCircle(p, s.hoverCircleRadius, colText, 0, 1.0f);
    }
    dl->PopClipRect();
}

void VectorScope::DrawControls(Settings& s) {
    const float u = UiScale();
    ImGui::Combo(pvText("编码方式","Encoding","符号化","인코딩"), &s.vectorMode, pvText("自动\0Rec.709 (SDR)\0PQ (HDR)\0","Auto\0Rec.709 (SDR)\0PQ (HDR)\0","自動\0Rec.709 (SDR)\0PQ (HDR)\0","자동\0Rec.709 (SDR)\0PQ (HDR)\0"));
    UiReset(s.vectorMode, UiDefaults().vectorMode);
    UiTip(pvText("选择矢量图的色度编码方式。","How pixels are encoded before the Y'CbCr chroma plot. PQ (HDR) works in "
          "absolute nits - right for HDR signals. Rec.709 (SDR) matches a classic "
          "SDR vectorscope.","色差の符号化方式を選択します。","벡터스코프 색차 인코딩을 선택합니다."));
    if (s.vectorPQ()) {
        ImGui::Checkbox(pvText("SDR 原色标记","SDR primary markers","SDR 原色マーカー","SDR 원색 표시"), &s.vectorSdrMarkers);
        UiReset(s.vectorSdrMarkers, UiDefaults().vectorSdrMarkers);
        UiTip(pvText("标出 SDR 原色与补色位置。","Small markers showing where fully saturated SDR primaries and "
              "secondaries land at the current SDR-white level - an orientation aid "
              "(nonstandard), well inside the fixed 75%/100% targets.","SDR の原色と補色を表示します。","SDR 원색과 보색을 표시합니다."));
    }
    ImGui::SliderFloat(pvText("轨迹亮度","Brightness","表示輝度","표시 밝기"), &s.vectorGain, 0.00005f, 1.0f, "%.5f", ImGuiSliderFlags_Logarithmic);
    UiReset(s.vectorGain, UiDefaults().vectorGain);
    UiTip(pvText("以对数刻度调整轨迹亮度。","How much each pixel hit brightens the plot (log scale). Raise it for "
          "small or dark sources, lower it for busy content.","対数目盛りで明るさを調整します。","로그 단위로 밝기를 조절합니다."));
    ImGui::SliderFloat(pvText("倍率","Scale","倍率","배율"), &s.vectorScale, 0.06f, 1.0f, "%.2f");
    UiReset(s.vectorScale, UiDefaults().vectorScale);
    UiTip(pvText("同时缩放轨迹与刻度。","Magnification of the chroma plane - the trace and the graticule targets "
          "scale together.","軌跡と目盛りを同時に拡大します。","궤적과 눈금을 함께 확대합니다."));
    ImGui::Checkbox(pvText("按源色着色","Colorize","元の色で表示","원본 색상"), &s.vectorColorize);
    UiReset(s.vectorColorize, UiDefaults().vectorColorize);
    UiTip(pvText("使用源像素颜色显示。","Tint the plot with the source pixels' actual colors instead of drawing "
          "it monochrome.","元の色で表示します。","원본 픽셀 색상을 사용합니다."));
    ImGui::SliderInt(pvText("点大小","Dot size","点のサイズ","점 크기"), &s.chromaDotRadius, 0, 6);
    UiReset(s.chromaDotRadius, UiDefaults().chromaDotRadius);
    UiTip(pvText("增大点径，让稀疏信号更清楚。","Thicken each plotted point by this many pixels - makes sparse traces "
          "easier to see (shared with the CIE scope).","点を大きくして見やすくします。","점 크기를 키워 가독성을 높입니다."));
    ImGui::Checkbox(pvText("显示色域轮廓","Extents (gamut outline)","色域の輪郭","색역 외곽선"), &s.vectorExtents);
    UiReset(s.vectorExtents, UiDefaults().vectorExtents);
    UiTip(pvText("显示源画面色度的外边界。","Outline the outermost chroma excursions - the source's actual color "
          "footprint - even where the trace is too faint to see.","色差分布の輪郭を表示します。","색차의 외곽선을 표시합니다."));
    if (s.vectorExtents) {
        ImGui::SameLine(); ImGui::SetNextItemWidth(110 * u);
        ImGui::SliderFloat("##exop", &s.vectorExtentsOpacity, 0.0f, 1.0f, "opacity %.2f");
        UiReset(s.vectorExtentsOpacity, UiDefaults().vectorExtentsOpacity);
    }
    ImGui::Checkbox(pvText("肤色线","Skin tone line","スキントーンライン","피부톤 선"), &s.vectorShowSkin);
    UiReset(s.vectorShowSkin, UiDefaults().vectorShowSkin);
    UiTip(pvText("显示传统肤色参考方向。","Reference line along the classic skin-tone hue (the \"I-line\"): skin of "
          "all complexions clusters along it, varying far more in saturation than "
          "in hue.","肌色の基準方向を表示します。","피부톤 기준선을 표시합니다."));
    if (s.vectorShowSkin) {
        ImGui::SliderFloat(pvText("肤色线角度","Skin angle","肌色の角度","피부톤 각도"), &s.vectorSkinAngleDeg, 90.0f, 160.0f, "%.1f deg");
        UiReset(s.vectorSkinAngleDeg, UiDefaults().vectorSkinAngleDeg);
        UiTip(pvText("按监看需求调整参考角度。","Angle of the skin-tone line. No exact standard exists and tools "
              "disagree slightly, so it's adjustable.","基準角度を調整します。","기준 각도를 조정합니다."));
    }
}
