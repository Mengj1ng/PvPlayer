// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Shadetail/HDRScopes v1.0.7 src/main.cpp. Reserve a toolbar row on compact docks.

        ImGuiViewport* vp = ImGui::GetMainViewport();
        ImGui::SetNextWindowPos(vp->WorkPos); ImGui::SetNextWindowSize(vp->WorkSize);
        ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2(0, 0));
        ImGui::Begin("##host", nullptr,
            ImGuiWindowFlags_NoTitleBar | ImGuiWindowFlags_NoResize | ImGuiWindowFlags_NoMove |
            ImGuiWindowFlags_NoScrollbar | ImGuiWindowFlags_NoScrollWithMouse | ImGuiWindowFlags_NoBackground |
            ImGuiWindowFlags_NoBringToFrontOnFocus | ImGuiWindowFlags_NoNavFocus);

        ImVec2 area0 = ImGui::GetWindowPos();
        ImVec2 area1 = ImVec2(area0.x + ImGui::GetWindowSize().x, area0.y + ImGui::GetWindowSize().y);
        int count = (int)g_set.layout;
        const float u = UiScale();
        // Reserve a small strip at the very top so the "10k" nit label isn't clipped.
        const bool compact = count > 1 && area1.x-area0.x < 850*u;
        ImVec2 scopeArea0 = ImVec2(area0.x, area0.y + (compact?32.f:39.f) * u);

        // Quad layout: when one column holds only fixed-aspect scopes
        // (vectorscope/CIE) and the other only stretchy ones, shift the
        // vertical split so the square column gets exactly the width its
        // graphs can use and the stretchy column takes the reclaimed space.
        // Never below 50% for the stretchy column (narrow windows stay 50/50).
        // Stacked: the same transposed — panel indices {0,2} form the top row,
        // {1,3} the bottom, and it's the horizontal divider that moves.
        const bool stacked = g_set.layoutStacked;
        float split = -1.0f;
        if (count == 4) {
            // Materialize any scope-type changes now so the split is computed
            // from the scopes actually drawn this frame (no one-frame lag).
            for (int i = 0; i < count; ++i) g_panels[i].EnsureScope(g_set.panelScope[i]);
            const float pad = 2.0f;  // matches LayoutRects
            // Divider axis: x across columns, or y across stacked rows. cell
            // is the cell's fixed extent on the other axis.
            float lo = stacked ? scopeArea0.y : scopeArea0.x, hi = stacked ? area1.y : area1.x;
            float cell = (stacked ? area1.x - scopeArea0.x : area1.y - scopeArea0.y) * 0.5f - pad;
            auto ideal = [&](int i) { return stacked ? IdealCellH(i, cell, g_set) : IdealCellW(i, cell, g_set); };
            auto pairIdeal = [&](int a, int b) {  // largest ideal extent; 0 = has a stretchy panel
                float ia = ideal(a), ib = ideal(b);
                return (ia > 0.0f && ib > 0.0f) ? std::max(ia, ib) : 0.0f;
            };
            float first = pairIdeal(0, 2), second = pairIdeal(1, 3);  // left/right, or top/bottom
            float mid = (lo + hi) * 0.5f;
            if (second > 0.0f && first <= 0.0f)      split = std::max(mid, hi - pad - second);
            else if (first > 0.0f && second <= 0.0f) split = std::min(mid, lo + pad + first);
        }
        auto& ratio=panelRatio;
        if(count==2||count==4){
            const float start=stacked?scopeArea0.y:scopeArea0.x;
            const float end=stacked?area1.y:area1.x;
            const float span=std::max(1.f,end-start);
            float& value=ratio[count==4][stacked];
            if(value>0) split=start+span*value;
            const float mark=split<0?start+span*.5f:split;
            ImGui::SetCursorScreenPos(stacked?ImVec2(area0.x,mark-3*u):ImVec2(mark-3*u,scopeArea0.y));
            ImGui::InvisibleButton("##pv-split",stacked?ImVec2(area1.x-area0.x,6*u):ImVec2(6*u,std::max(1.f,area1.y-scopeArea0.y)));
            if(ImGui::IsItemHovered()||ImGui::IsItemActive()){
                ImGui::SetMouseCursor(stacked?ImGuiMouseCursor_ResizeNS:ImGuiMouseCursor_ResizeEW);
                ImGui::GetWindowDrawList()->AddRectFilled(ImGui::GetItemRectMin(),ImGui::GetItemRectMax(),IM_COL32(117,166,231,140),3*u);
                if(ImGui::IsMouseDoubleClicked(0))value=0;
                else if(ImGui::IsItemActive()&&ImGui::IsMouseDragging(0)){
                    const auto pos=ImGui::GetIO().MousePos;
                    value=std::clamp(((stacked?pos.y:pos.x)-start)/span,.24f,.76f);
                }
            }
        }
        ImVec2 r0[4], r1[4]; LayoutRects(scopeArea0, area1, count, stacked, split, r0, r1);
        for (int i = 0; i < count; ++i)
        {
            ImVec2 top=r0[i];
            if(count>1 && r1[i].y-top.y>110*u) top.y+=30*u;
            g_panels[i].Draw(i, top, r1[i], input, g_set, g_sdrWhiteNits, probe, uiB);
            if(ImGui::IsWindowHovered() && !ImGui::IsAnyItemHovered() &&
               ImGui::IsMouseDoubleClicked(0) && ImGui::IsMouseHoveringRect(top,r1[i]))
                expandPanel(i,count);
        }

        ImDrawList* dl = ImGui::GetWindowDrawList();
        // Per-panel combos sit right of each scope's left label margin (30px
        // for the waveform nit labels) so they never cover the numbers.
        auto panelComboX = [&](int) {return 7.f*u;};

        // Top-right strip geometry (the readout needs it to dodge the buttons).
        const float comboW = ScopeComboWidth(g_set.panelScope[0]);
        float stripY = area0.y + (compact?4.f:11.f) * u;                                       // 5px down to clear the 10k line
        float stripX = area1.x - 240 * u - (count == 1 ? comboW + 8 * u : 0);  // 80px right, snug in the corner

        // Hover readout: centered over the widest panel touching the top edge
        // (with an off-center quad split that's the stretchy scope, which has
        // room to spare), so it clears the divider and the fixed-aspect graphs.
        // Candidates (indices): 0/1 side by side, 0 alone in stacked 2-up, 0/2
        // in the stacked quad. A width tie goes to a stretchy scope over a
        // fixed-aspect one — the stacked quad's top cells always tie, and a
        // square's graph is exactly where the readout would land — else to the
        // lower index.
        auto stretchy = [&](int i) { IScope* sc = g_panels[i].Scope(); return !sc || sc->AspectRatio() <= 0.0f; };
        int rp = 0;
        for (int i = 1; i < count; ++i) {
            if (r0[i].y >= r0[0].y + 1.0f) continue;  // only panels on the top edge
            float dw = (r1[i].x - r0[i].x) - (r1[rp].x - r0[rp].x);
            if (dw > 1.0f || (fabsf(dw) <= 1.0f && stretchy(i) && !stretchy(rp))) rp = i;
        }
        ImVec2 readout0 = (count == 1) ? area0 : ImVec2(r0[rp].x, scopeArea0.y-5*u);
        ImVec2 readout1 = (count == 1) ? area1 : ImVec2(r1[rp].x, area1.y);
        // That panel's scope combo sits at its top-left; dodge it (and the strip).
        const float avoidRightX = (count > 1)
            ? r0[rp].x + panelComboX(rp) + ScopeComboWidth(g_set.panelScope[rp]) + 8 * u : -1.0f;
        DrawHoverReadout(probe, g_set, g_sdrWhiteNits, peakLRGB, avgLum, peaksValid, readout0, readout1,
                         stripX, avoidRightX);

        // Opaque widget backgrounds for the floating top strips (so they read
        // clearly over the scope graphs instead of being semi-transparent).
        auto pushOpaqueWidgets = [] {
            ImGui::PushStyleColor(ImGuiCol_Button,        ImVec4(.028f,.035f,.05f, 1.0f));
            ImGui::PushStyleColor(ImGuiCol_ButtonHovered, ImVec4(.03f,.11f,.25f, 1.0f));
            ImGui::PushStyleColor(ImGuiCol_ButtonActive,  ImVec4(.02f,.12f,.32f, 1.0f));
            ImGui::PushStyleColor(ImGuiCol_FrameBg,        ImVec4(.023f,.029f,.042f, 1.0f));
            ImGui::PushStyleColor(ImGuiCol_FrameBgHovered, ImVec4(.041f,.055f,.073f, 1.0f));
            ImGui::PushStyleColor(ImGuiCol_FrameBgActive,  ImVec4(.007f,.07f,.19f, 1.0f));
        };

        // Top-right strip: (single layout) [scope combo] [Zoom] [1][2][4][Controls].
        // The whole floating-controls layer fades while the cursor is outside
        // the window (Preferences > Idle controls opacity).
        ImGui::PushStyleVar(ImGuiStyleVar_Alpha, g_ctrlAlpha);
        ImGui::SetCursorScreenPos(ImVec2(std::max(stripX,area0.x+3), stripY));
        pushOpaqueWidgets();
        if (count == 1) {
            ImGui::PushID(3000);
            ScopeCombo("##sc0", g_set.panelScope[0], true); ImGui::PopID(); ImGui::SameLine();
        }
        char zlbl[32]; snprintf(zlbl, sizeof(zlbl), pvText("缩放 %.2fx","Zoom %.2fx","倍率 %.2fx","확대 %.2fx"), g_set.zoom[0]);
        if (count > 1 || area1.x-area0.x>410*u) {
        if (ImGui::Button(zlbl)) { for (int i = 0; i < 4; ++i) { g_set.zoom[i] = 1; g_set.panX[i] = g_set.panY[i] = 0; } }
        ImGui::SameLine();
        }
        // Right-clicking 2 or 4 flips the stacked option (same as Controls > Layout).
        ImGui::SetCursorScreenPos(ImVec2(area1.x-157*u,stripY));
        if(count==1) ImGui::PushStyleColor(ImGuiCol_Button,ImVec4(.006f,.049f,.181f,1));
        if(ImGui::Button("1",ImVec2(20*u,21*u))) g_set.layout=LayoutMode::Single;
        if(count==1) ImGui::PopStyleColor();

        ImGui::SetCursorScreenPos(ImVec2(area1.x-134*u,stripY));
        if(count==2) ImGui::PushStyleColor(ImGuiCol_Button,ImVec4(.006f,.049f,.181f,1));
        if(ImGui::Button("2",ImVec2(20*u,21*u))) g_set.layout=LayoutMode::SideBySide;
        if(count==2) ImGui::PopStyleColor();
        if(UiResetClicked()) g_set.layoutStacked=!g_set.layoutStacked;
        ImGui::SetCursorScreenPos(ImVec2(area1.x-111*u,stripY));
        if(count==4) ImGui::PushStyleColor(ImGuiCol_Button,ImVec4(.006f,.049f,.181f,1));
        if(ImGui::Button("4",ImVec2(20*u,21*u))) g_set.layout=LayoutMode::Quad;
        if(count==4) ImGui::PopStyleColor();
        if(UiResetClicked()) g_set.layoutStacked=!g_set.layoutStacked;
        ImGui::SetCursorScreenPos(ImVec2(area1.x-85*u,stripY));
        float ctrlBtnX=ImGui::GetCursorScreenPos().x;
        if (ImGui::Button(pvText("控制","Controls","設定","설정"))) g_showControls = !g_showControls;
        ImGui::PopStyleColor(6);

        // In multi-layout, each panel gets its own scope combo at its top-left.
        if (count > 1) {
            pushOpaqueWidgets();
            for (int i = 0; i < count; ++i) {
                ImGui::SetCursorScreenPos(ImVec2(r0[i].x + panelComboX(i), r0[i].y + 6 * u));
                ImGui::PushID(2000 + i);
                ScopeCombo("##sc", g_set.panelScope[i], true);
                ImGui::PopID();
            }
            ImGui::PopStyleColor(6);
        }
        ImGui::PopStyleVar();  // floating-controls fade alpha

        // Bottom-right FPS.
        if (g_set.showFps) {
            char fps[32]; snprintf(fps, sizeof(fps), "%.0f FPS", ImGui::GetIO().Framerate);
            float fsz = ImGui::GetFontSize() * 0.85f;            // slightly smaller font
            float w = ImGui::CalcTextSize(fps).x * 0.85f;
            dl->AddText(ImGui::GetFont(), fsz, ImVec2(area1.x - w - 16 * u, area1.y - 24 * u),  // 6px left, 2px up
                        IM_COL32(200, 200, 200, 220), fps);
        }

        ImGui::End();
        ImGui::PopStyleVar();

        // Controls popup appears just under the Controls button.
        DrawControlsWindow(ctrlBtnX, area0.y + 34 * u);
