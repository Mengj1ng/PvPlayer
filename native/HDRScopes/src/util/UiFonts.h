// Build text at native pixel density even on a 96 DPI monitor.
#pragma once

#include "util/Common.h"
#include "imgui.h"
#include "../../../locale.h"

inline void BuildUiFonts(ImGuiIO& io, float s, float base=14.f) {
    io.Fonts->Clear();
    io.FontGlobalScale = 1.0f;
    bool ttf = false;
    {
        ImFontConfig config;
        config.OversampleH=2;
        config.OversampleV=2;
        config.RasterizerMultiply=1.07f;
        char path[MAX_PATH];
        UINT n = GetWindowsDirectoryA(path, MAX_PATH);
        if (n > 0 && n < MAX_PATH - 20) {
            strcat_s(path, "\\Fonts\\segoeui.ttf");
            if (GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES)
                ttf = io.Fonts->AddFontFromFileTTF(path, (float)(int)(base * s + 0.5f),&config) != nullptr;
        }
    }
    if (ttf && pvLanguage!=1) {
        static ImVector<ImWchar> ranges;
        ranges.clear();
        ImFontGlyphRangesBuilder builder;
        builder.AddText(pvGlyphs());
        builder.BuildRanges(&ranges);
        const char* candidates[]={pvText("msyh.ttc","","YuGothM.ttc","malgun.ttf"), "msyh.ttc","msgothic.ttc","malgun.ttf"};
        for(auto file:candidates){
            char path[MAX_PATH];
            auto n=GetWindowsDirectoryA(path,MAX_PATH);
            if(!n||n>MAX_PATH-32)break;
            strcat_s(path,"\\Fonts\\");strcat_s(path,file);
            if(GetFileAttributesA(path)==INVALID_FILE_ATTRIBUTES)continue;
            ImFontConfig cfg;
            cfg.MergeMode=true;
            cfg.OversampleH=2;
            cfg.OversampleV=1;
            cfg.RasterizerMultiply=1.14f;
            io.Fonts->AddFontFromFileTTF(path,(float)(int)(base*s+0.5f),&cfg,ranges.Data);
        }
    }
    if (!ttf) {
        io.Fonts->AddFontDefault();
        // The default atlas is always 13px, so scale it in either direction.
        // This also makes the documented 0.5..1.0 test overrides scale the font
        // together with the style and explicitly-sized widgets.
        io.FontGlobalScale = s;
    }
}
