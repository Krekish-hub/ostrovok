// Картинка окна на гибкой сетке. Собрать заново:
//   fxc /nologo /T vs_4_0 /E vs /O3 /Fo vs.cso pour.hlsl
//   fxc /nologo /T ps_4_0 /E ps /O3 /Fo ps.cso pour.hlsl
cbuffer C : register(b0) {
    float2 size;  // лист, пиксели
    float shade;  // сила тени
    float fade;   // видимость всего
    float round;  // скругление углов, пока окно ещё ровное
    float blur;   // мягкость тени, пиксели
    float2 none;
};
Texture2D pic : register(t0);
SamplerState soft : register(s0);

struct I { float2 p : POSITION; float4 e : TEXCOORD0; float v : TEXCOORD1; };
struct O { float4 p : SV_Position; float4 e : TEXCOORD0; float3 w : TEXCOORD1; };

O vs(I i) {
    O o;
    o.p = float4(i.p.x / size.x * 2 - 1, 1 - i.p.y / size.y * 2, 0, 1);
    o.e = i.e;  // края строки: левый, правый; верх и низ всей картинки
    o.w = float3(i.p, i.v);
    return o;
}

float4 ps(O i) : SV_Target {
    float2 at = i.w.xy;
    float u = (at.x - i.e.x) / max(i.e.y - i.e.x, 0.001);
    float4 c = pic.Sample(soft, float2(u, i.w.z));
    // край наклонный, поэтому расстояние до него меряем в шагах между пикселями
    float left = at.x - i.e.x, right = i.e.y - at.x;
    float in_x = min(left / max(fwidth(left), 0.0001), right / max(fwidth(right), 0.0001));
    float in_y = min(at.y - i.e.z, i.e.w - at.y);
    float2 q = round - float2(min(left, right), in_y);
    float corner = round + 0.5 - length(max(q, 0));
    float a = saturate(in_x + 0.5) * saturate(in_y + 0.5) * (round > 0 ? saturate(corner) : 1);
    c *= a;
    float2 off = max(0, -float2(min(left, right), in_y));
    float s = shade * exp(-dot(off, off) / (2 * blur * blur));
    return float4(c.rgb, c.a + s * (1 - c.a)) * fade;
}
