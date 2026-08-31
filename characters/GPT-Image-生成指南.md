# 用 GPT Image 生成角色素材

搭配 [`素材清单.md`](素材清单.md) 看：那份是「要什么」，这份是「怎么用 AI 做出来」。

---

## 一、结论先说：可以，但只能做静态图

GPT Image **不能生成动画**，只能出单张。所以路线是 **静态 PNG + 引擎补动效**，
不是「AI 直接给你 GIF」。

为此我改了引擎：**静态素材（`.png` / `.jpg`）会自动叠一层 CSS 待机动效**——
平静时呼吸起伏、开心时蹦跳、狂喜时摇摆、沮丧时下沉、异常时闪烁。所以一张不会动的
PNG 放进去，宠物也不会僵在屏幕上。

> 动图（`.gif` / `.webp` / `.apng`）不会叠这层，避免和素材自带动画打架。
> APNG 请存成 `.apng` 扩展名，存成 `.png` 会被当成静态图多叠一层动。

这条路线的真实效果：**第 1 档 4 张图，观感相当能看**。想要真正的逐帧动画（走路循环、
甩尾巴），GPT Image 帮不了你，那是另一个量级的工作，见文末。

---

## 二、三个硬限制和对策

| 限制 | 表现 | 对策 |
|---|---|---|
| **不能出动画** | 只有静态图 | 引擎的 CSS 待机动效已解决（上面那段） |
| **跨次生成角色会走样** | 13 次生成 = 13 只略微不同的角色，毛色、耳朵、比例都在飘 | **先定一张 master，之后每次都用 `images.edit` 带上 master 当参考图** |
| **构图约束不可靠** | 「脚贴底边」「同一缩放」这类要求它经常做不到，角色在画布里位置和大小乱跑 | **`tools/prep_sprites.py` 批量对齐**——统一缩放基准 + 居中贴底，机械解决 |

另外两个小的：

- **尺寸只有 1024×1024 / 1024×1536 / 1536×1024**。不是问题，生成大图再缩小，
  缩小反而更清晰锐利。
- **透明边缘可能有半透明杂边**。脚本会把 alpha 低于阈值的像素清成纯透明。

---

## 三、工作流

```
1. 定角色设定（一句话，之后每次复用）
        ↓
2. 生成 master idle —— 多试几轮，挑最满意的那张
        ↓
3. 以 master 为参考图，逐个生成其余状态（保一致性）
        ↓
4. python tools/prep_sprites.py raw/ -o characters/my-pet
        ↓
5. 写 pack.json → 托盘「重新扫描角色」→ 选中
```

**建议第一轮只做第 1 档 4 张**（`idle` / `happy` / `boring` / `sleep`），
跑通看效果再决定要不要补到 7 张、13 张。这 4 张就能覆盖全部 9 种情绪。

---

## 四、提示词

### 4.1 三个固定块（每次生成都原样粘贴）

**A. 角色设定** —— 你自己填，越具体越稳，定下来就别改：

```
a small round orange tabby cat mascot, big amber eyes, cream-colored belly,
a tiny red scarf around its neck, short stubby limbs
```

> 写死可辨识的特征（颜色 + 一件配饰 + 体型），这是一致性的锚。
> 「a cute cat」这种太泛的描述，每次生成都会给你一只不同的猫。

**B. 风格锚点** —— 建议直接用这段，不确定就别改：

```
chibi mascot style, 2D game sprite art, soft rounded shapes,
thick clean outlines, flat cel shading with subtle soft gradients,
warm friendly palette, high detail, crisp edges
```

**C. 硬性约束** —— **这段最重要，一个字都别删**：

```
full body visible from head to feet, character centered horizontally,
standing on an invisible ground line at the very bottom of the frame,
facing to the right in a 3/4 view,
isolated on a fully transparent background,
no background elements, no ground, no cast shadow, no drop shadow,
no text, no watermark, no border, no frame, no color swatches,
single character only, consistent character scale
```

几个关键点解释一下：

- **facing to the right** —— 引擎向左移动时会用 `scaleX(-1)` 翻转。画反了宠物会一直背对你。
- **no cast shadow / no drop shadow** —— 阴影由引擎用 CSS 加，素材里烤死的阴影在桌面上很假。
- **no background / no ground** —— 窗口是透明的，任何背景都会变成一个方块。
- **single character only** —— 不加这句它爱给你画表情三视图或多个姿势拼板。

完整提示词 = `A + B + C + 状态描述`。

### 4.2 各状态的姿势描述

拼在固定块后面。**第 1 档四张**：

| 动作 | 姿势描述 |
|---|---|
| `idle` | `standing relaxed in a neutral pose, arms at its sides, calm gentle smile, eyes open looking forward` |
| `happy` | `bouncing cheerfully, arms raised up, big open joyful smile, eyes squeezed shut with happiness` |
| `boring` | `slouching with shoulders dropped, head hanging down, half-lidded tired eyes, dejected drooping posture` |
| `sleep` | `curled up asleep, eyes closed peacefully, head resting down, relaxed content expression` |

**第 2 档再加三张**：

| 动作 | 姿势描述 |
|---|---|
| `moving` | `mid walk-cycle stride, one leg forward one leg back, leaning slightly forward, determined cheerful expression` |
| `wave` | `waving one hand high in greeting, cheerful open smile, looking toward the viewer` |
| `jumping` | `leaping high into the air, legs tucked up, excited surprised expression, motion energy` |

**第 3 档补全**：

| 动作 | 姿势描述 |
|---|---|
| `ecstatic` | `dancing with both arms thrown up in celebration, huge ecstatic grin, sparkling star-shaped eyes` |
| `worried` | `glancing nervously to the side, furrowed worried brow, one paw raised near its mouth, a single sweat drop` |
| `sad` | `crouching down hugging its knees, teary glistening eyes, ears and head drooping low` |
| `crash` | `lying flat on its back, limbs splayed out, spiral dizzy eyes, completely defeated` |
| `nodata` | `tilting its head in confusion, puzzled expression, one large question mark floating above its head` |
| `play` | `crouched down playfully batting at a small ball, cheerful focused expression` |

### 4.3 出问题时的修正话术

| 现象 | 加这句 |
|---|---|
| 背景不透明 / 有格子 | `the background must be fully transparent alpha, absolutely no background pixels` |
| 只画了半身 | `zoom out, the entire body including both feet must be fully inside the frame with margin` |
| 画了多个姿势拼板 | `exactly one single character in one single pose, not a character sheet, not a grid` |
| 角色朝左了 | `the character must face toward the right side of the image` |
| 带了地面阴影 | `remove the ground and any shadow beneath the character, it must float on pure transparency` |
| 风格和 master 不一致 | 换用 `images.edit` 带上 master 参考图，并加 `keep the exact same character design, colors, proportions and art style as the reference image` |

---

## 五、API 调用

用 API 比在 ChatGPT 界面里做好得多：能直接要透明背景、能带参考图保一致性、能批量跑。

```python
import base64
from pathlib import Path
from openai import OpenAI

client = OpenAI()

CHARACTER = (
    "a small round orange tabby cat mascot, big amber eyes, cream-colored belly, "
    "a tiny red scarf around its neck, short stubby limbs"
)
STYLE = (
    "chibi mascot style, 2D game sprite art, soft rounded shapes, "
    "thick clean outlines, flat cel shading with subtle soft gradients, "
    "warm friendly palette, high detail, crisp edges"
)
CONSTRAINTS = (
    "full body visible from head to feet, character centered horizontally, "
    "standing on an invisible ground line at the very bottom of the frame, "
    "facing to the right in a 3/4 view, "
    "isolated on a fully transparent background, "
    "no background elements, no ground, no cast shadow, no drop shadow, "
    "no text, no watermark, no border, no frame, no color swatches, "
    "single character only, consistent character scale"
)

POSES = {
    "idle": "standing relaxed in a neutral pose, arms at its sides, calm gentle smile, eyes open looking forward",
    "happy": "bouncing cheerfully, arms raised up, big open joyful smile, eyes squeezed shut with happiness",
    "boring": "slouching with shoulders dropped, head hanging down, half-lidded tired eyes, dejected drooping posture",
    "sleep": "curled up asleep, eyes closed peacefully, head resting down, relaxed content expression",
}

RAW = Path("raw")
RAW.mkdir(exist_ok=True)


def save(resp, name):
    Path(RAW / f"{name}.png").write_bytes(base64.b64decode(resp.data[0].b64_json))
    print("saved", name)


# ---- 第 1 步：生成 master（多跑几次，人工挑一张最满意的留下）----
def make_master():
    resp = client.images.generate(
        model="gpt-image-1",
        prompt=f"{CHARACTER}. {STYLE}. {CONSTRAINTS}. {POSES['idle']}",
        size="1024x1024",
        quality="high",
        background="transparent",
        output_format="png",
    )
    save(resp, "idle")


# ---- 第 2 步：以 master 为参考图生成其余状态 ----
def make_rest():
    master = RAW / "idle.png"
    for name, pose in POSES.items():
        if name == "idle":
            continue
        resp = client.images.edit(
            model="gpt-image-1",
            image=[open(master, "rb")],
            prompt=(
                f"Keep the exact same character design, colors, proportions and art style "
                f"as the reference image. {STYLE}. {CONSTRAINTS}. Now show it: {pose}"
            ),
            size="1024x1024",
            quality="high",
            background="transparent",
        )
        save(resp, name)


if __name__ == "__main__":
    make_master()
    # 挑好 master 之后再把下面这行放开
    # make_rest()
```

几点说明：

- `background="transparent"` 需要配合 `output_format="png"`（或 `webp`），jpeg 不支持透明。
- gpt-image-1 返回的是 base64（`b64_json`），不是 URL，所以要 `base64.b64decode`。
- **先只跑 `make_master()`**，多试几轮挑一张最满意的，再跑 `make_rest()`。
  master 定了整套素材的调性，这一步值得多花点时间。
- 参数细节以 OpenAI 官方文档为准，接口偶尔会调整。

**不想用 API 的话**：在 ChatGPT 里也能生成，把上面的完整提示词粘进去即可，
但透明背景要额外确认，多半得再手动抠一次背景，而且保一致性会麻烦很多。

---

## 六、后处理

生成完的原图丢在一个目录里，跑：

```bash
pip install pillow
python tools/prep_sprites.py raw/ -o characters/my-pet
```

脚本做三件事：

1. **清杂边**：alpha 低于阈值的像素压成纯透明，去掉 AI 常见的半透明毛边
2. **统一缩放**：以所有图里**内容最高的那张**为基准统一缩放——不是每张单独 fit，
   那样只会让「忽大忽小」更严重
3. **对齐**：裁到实际内容后，水平居中、垂直贴底放进目标画布，顶部留 8px 给蹦跳动效

常用参数：

```bash
--size 150x162    # pack.json 里写的显示尺寸，默认 150x162
--scale 3         # 实际导出 3 倍（450x486），高分屏更清晰；pack.json 仍填 150x162
--headroom 8      # 顶部预留的透明留白
--alpha-threshold 24   # 杂边清理阈值，边缘发虚就调高
```

输出会打印每张的实际尺寸和体积，超过 500 KB 会标记提醒。

---

## 七、pack.json

第 1 档四张，直接抄（注意扩展名是 `.png`，会自动启用 CSS 待机动效）：

```json
{
  "id": "my-pet",
  "name": "小橘",
  "author": "你的名字",
  "version": "1.0.0",
  "size": [150, 162],
  "states": {
    "idle": "idle.png",
    "happy": "happy.png",
    "boring": "boring.png",
    "sleep": "sleep.png"
  },
  "moods": {},
  "behaviors": {
    "random_states": ["happy"],
    "interval_ms": [12000, 25000],
    "duration_ms": 2600,
    "wander_interval_ms": null,
    "move_state": null
  }
}
```

`"moods": {}` = 全走兜底链，4 张图自动覆盖 9 种情绪。
`wander_interval_ms: null` 是因为还没有走路图，先别让它溜达（静态图滑行看着很怪）。
等补上 `moving.png` 再改成 `[30000, 60000]` 和 `"move_state": "moving"`。

---

## 八、验收

- [ ] 拖到深色和浅色桌面各看一眼，边缘没有白边或灰边
- [ ] 四个状态放在一起看，像**同一只**角色（毛色、比例、配饰一致）
- [ ] 角色都朝右
- [ ] 切换情绪时大小没有跳变（脚本处理过就不会有）
- [ ] 单文件 < 500 KB
- [ ] 托盘「角色」→「重新扫描角色」能看到，选中后正常显示

看日志排错：`%LOCALAPPDATA%\com.dingpan.pet\logs\`，`pack.json` 有问题会有明确报错。

---

## 九、想要真正的逐帧动画？

GPT Image 做不到，可选路线，按性价比排序：

1. **就用静态图 + CSS 动效**（当前方案）——成本最低，效果够用，建议先跑这条
2. **GPT Image 出关键姿势 → 手工补中间帧**：比如 idle 出「站立」和「微微下蹲」两张，
   在 Aseprite 里做个 2~4 帧循环。工作量可控，效果提升明显
3. **图生视频再抽帧**（Runway / Kling 等）→ 抽 4~8 帧导成 GIF。
   角色一致性和透明背景都不好保证，需要大量返工
4. **手绘 / 买授权** —— 质量天花板最高

真要动起来，**路线 2 性价比最高**：AI 出形，你只补几帧位移。
