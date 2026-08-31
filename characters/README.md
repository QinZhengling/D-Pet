# 角色包（characters）

> 想自己画素材？先看 **[素材清单.md](素材清单.md)** —— 要画几张、尺寸格式怎么定、
> 可直接抄的 pack.json 都在那里。本文是格式参考。

**一个文件夹 = 一个角色。** 放进来就会被自动发现，不用改任何代码，也不用重新编译。
托盘菜单「切换角色」里能看到所有可用角色。

```
characters/
├── default/            # 内置小猫（纯 SVG，没有素材文件）
│   └── pack.json
└── my-pet/             # 你自己的角色
    ├── pack.json
    ├── idle.gif
    ├── happy.gif
    ├── boring.gif
    └── sleep.gif
```

## 搜索位置

按顺序找，先找到的优先（同 id 只生效一个）：

1. 当前工作目录的 `characters/`（开发时 = 项目根）
2. 上一层目录的 `characters/`
3. exe 同级目录的 `characters/`（绿色版）
4. `%APPDATA%\dingpan-pet\characters\`（安装版，托盘菜单能直接打开）

## pack.json

```jsonc
{
  "id": "my-pet",              // 唯一标识，建议与文件夹同名
  "name": "小白",               // 显示名
  "author": "谁画的",
  "version": "1.0.0",
  "size": [150, 162],          // 宠物显示尺寸（像素），窗口会自动适配

  // 动作名 -> 文件名（相对本文件夹）。支持 gif / png / apng / webp / jpg
  "states": {
    "idle":    "idle.gif",
    "happy":   "happy.gif",
    "jumping": "jumping.gif",
    "boring":  "boring.gif",
    "sleep":   "sleep.gif",
    "moving":  "moving.gif",
    "wave":    "wave.gif"
  },

  // 情绪 -> 动作。不写的情绪会自动兜底（见下），不需要为九种情绪都出图
  "moods": {
    "ecstatic": "jumping",
    "happy":    "happy",
    "smile":    "happy",
    "calm":     "idle",
    "worried":  "boring",
    "sad":      "boring",
    "crash":    "sleep",
    "sleeping": "sleep",
    "no_data":  "idle"
  },

  // 待机时的自动行为
  "behaviors": {
    "random_states": ["wave", "jumping"],   // 随机播这些动作
    "interval_ms": [12000, 25000],          // 两次随机动作的间隔
    "duration_ms": 2600,                    // 一个动作播多久
    "wander_interval_ms": [30000, 60000],   // 多久自己溜达一次；null = 不溜达
    "move_state": "moving"                  // 溜达时播的动作
  }
}
```

`states` 和 `moods` 之外的字段都能省，省了就用默认值。

## 兜底规则

`moods` 里没写的情绪，会按下面的优先级找**这个角色实际有**的动作，找不到就用 `idle`：

| 情绪 | 兜底顺序 |
|---|---|
| ecstatic 狂喜 | ecstatic → jumping → dance → happy → play → idle |
| happy 开心 | happy → jumping → play → idle |
| smile 微笑 | smile → happy → idle |
| calm 平静 | calm → idle |
| worried 不安 | worried → boring → idle |
| sad 沮丧 | sad → boring → idle |
| crash 崩溃 | crash → dead → sleep → boring → idle |
| sleeping 休市 | sleeping → sleep → boring → idle |
| no_data 数据异常 | nodata → boring → idle |

所以**最少只要一个 `idle`** 就能跑起来，之后想细化再逐个补动作。

## 素材版权

只放你有权使用的素材：自己画的、买了授权的、或明确允许再分发的（CC0 / CC-BY 等）。
从别的桌宠项目里拷素材通常是不行的——它们的美术资源多半有单独的、比代码严格得多的
授权条款，即使代码是开源的。
