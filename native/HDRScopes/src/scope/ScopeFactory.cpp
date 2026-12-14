#include "../../../locale.h"
#include "scope/ScopeFactory.h"
#include "scope/WaveformScope.h"
#include "scope/HistogramScope.h"
#include "scope/VectorScope.h"
#include "scope/CIEScope.h"

std::unique_ptr<IScope> CreateScope(ScopeType type) {
    switch (type) {
    case ScopeType::Waveform:    return std::make_unique<WaveformScope>();
    case ScopeType::Histogram:   return std::make_unique<HistogramScope>();
    case ScopeType::Vectorscope: return std::make_unique<VectorScope>();
    case ScopeType::CIE:         return std::make_unique<CIEScope>();
    case ScopeType::Parade:      return std::make_unique<WaveformScope>(); // (parade later)
    default:                     return std::make_unique<WaveformScope>();
    }
}

const char* ScopeTypeName(ScopeType type) {
    switch (type) {
    case ScopeType::Waveform:    return pvText("波形","Waveform","波形","파형");
    case ScopeType::Parade:      return pvText("分量","Parade","パレード","퍼레이드");
    case ScopeType::Histogram:   return pvText("直方图","Histogram","ヒストグラム","히스토그램");
    case ScopeType::Vectorscope: return pvText("矢量图","Vectorscope","ベクトル","벡터스코프");
    case ScopeType::CIE:         return pvText("CIE 色度图","CIE Chromaticity","CIE 色度図","CIE 색도");
    default:                     return pvText("波形","Waveform","波形","파형");
    }
}
