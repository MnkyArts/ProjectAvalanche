declare extern type Element with
end

declare extern type Timer with
end

declare extern type LatentHandle with
end

export type NetValue = nil | boolean | number | string | Element | { [any]: any }
export type BindableKey = "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f10" | "f11" | "f12" | "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "num_0" | "num_1" | "num_3" | "num_7" | "num_9" | "num_add" | "num_sub" | "num_mul" | "num_div" | "num_dec" | "b" | "m" | "o" | "p" | "u" | "," | "." | "/" | ";" | "'" | "[" | "]" | "-" | "=" | "`" | "\\" | "insert" | "pause" | "scroll" | "del" | "up" | "down" | "left" | "right" | "enter" | "bksp" | "dp_up" | "dp_down" | "dp_left" | "dp_right" | "pad_a" | "pad_b" | "pad_x" | "pad_y" | "pad_lb" | "pad_rb" | "pad_view" | "pad_menu" | "pad_ls" | "pad_rs" | "a" | "c" | "d" | "e" | "f" | "g" | "h" | "i" | "j" | "k" | "l" | "n" | "q" | "r" | "s" | "t" | "v" | "w" | "x" | "y" | "z" | "space" | "mouse1" | "mouse2" | "mouse3" | "wheel_up" | "wheel_dn" | "f1"
export type LatentStatus = { total: number, sent: number, percent: number }
export type Vec3 = { x: number, y: number, z: number }
export type RiderState = { name: string, position: Vec3, velocity: Vec3?, speed: number?, air: boolean?, grind: boolean?, trick: string?, score: number?, health: number?, finished: boolean?, isLocal: boolean }
export type Instance = { mode: string, drop: string, state: "lobby" | "countdown" | "running" | "results", clock: number }
export type Standing = { rider: Element?, name: string, place: number, value: number, finished: boolean }
export type ContentInfo = { id: string, kind: string, source: string, layer: string }
export type InstanceInfo = { id: number, mode: string, drop: string, state: "lobby" | "loading" | "countdown" | "running" | "results", round: number, clock: number }
export type ServerStanding = { rider: Element?, name: string, place: number, state: "racing" | "finished" | "failed" | "left" | "invalidated", clock: number, points: number, split: number? }
export type ServerRiderState = { name: string, number: number, progress: "joined" | "dressed" | "loaded" | "ready" | "away", status: "joining" | "loading" | "intro" | "riding" | "away" | "spectating" | "finished", ping: number, position: Vec3?, velocity: Vec3?, speed: number?, split: number?, clock: number?, points: number?, finished: boolean }
export type MarkerOptions = { heading: number?, size: number?, color: number?, visible: boolean? }
export type ServerMarkerOptions = { heading: number?, size: number?, color: number?, visible: boolean?, instance: Element? }
export type TextOptions = { size: number?, align: ("left" | "center" | "right")?, shadow: boolean? }
export type GameState = { state: "boot" | "main_menu" | "menu" | "loading" | "ride" | "paused" | "results", view: string?, session: boolean, event: string? }
export type Screen = { width: number, height: number, stageX: number, stageY: number, stageWidth: number, stageHeight: number }
export type Point = { x: number, y: number }
export type RiderProfile = { id: string, name: string, xp: number, level: number }
export type Profile = { credits: number, riders: { RiderProfile }, items: { string } }
export type MusicOptions = { from: number?, fade: number? }
export type MusicState = { id: string, position: number, length: number, playing: boolean, volume: number, held: boolean }
export type PadState = { input: "keyboard" | "pad", kind: "none" | "xbox" | "playstation" | "nintendo" | "other" }
export type UserFile = { id: string, name: string, bytes: number }
export type PickOptions = { kind: "image" | "audio" | "movie", title: string? }
export type ViewCamera = { yaw: number?, pitch: number?, distance: number?, target: Vec3? }
export type ViewOptions = { rider: string?, suit: string?, board: string?, gear: NetValue?, item: string?, model: string?, material: string?, object: string?, anim: string?, hold: number?, lighting: string?, camera: ViewCamera? }
export type RenderOptions = { name: string, width: number, height: number, rider: string?, suit: string?, board: string?, gear: NetValue?, item: string?, model: string?, material: string?, object: string?, anim: string?, hold: number?, lighting: string?, camera: ViewCamera? }
export type ScreenRect = { x: number, y: number, width: number, height: number }
export type ScreenAnchor = { stage: ScreenRect, window: ScreenRect?, visible: boolean, alpha: number, kind: "clip" | "list" | "grid" | "text" | "shape" | "bitmap", transition: "entering" | "shown" | "leaving", item: number?, cell: ScreenRect? }
export type ItemSpec = { name: string, base: string, title: string, rarity: number, level: number?, stats: NetValue?, rider: string?, textures: NetValue?, look: NetValue? }
export type ItemUpdate = { id: string, title: string?, textures: NetValue?, look: NetValue? }
export type ItemTexture = { material: string, param: "diffuseTexture" | "normalTexture" | "specularTexture" | "ambOcclusionTexture", image: string }
export type ItemStat = { stat: number, value: number }
export type RestockRequest = { kind: number, rarity: number?, level: number?, slot: number?, rider: string? }
export type ItemInfo = { id: string, title: string, base: string, kind: number, slot: number, level: number, rarity: number, cost: number, stats: { ItemStat }, rider: string?, owned: boolean, equipped: boolean, offered: boolean }
export type ActionBinding = { key: string?, keyName: string?, pad: string?, padName: string? }
export type OnClientResourceStartHandler = () -> ()
export type OnClientResourceStopHandler = () -> ()
export type OnClientElementDataChangeHandler = (key: string, old: NetValue, new: NetValue) -> ()
export type OnClientRenderHandler = () -> ()
export type OnClientKeyHandler = (key: BindableKey, down: boolean) -> ()
export type OnClientRiderLandHandler = (airTime: number, bail: boolean) -> ()
export type OnClientTrickHandler = (name: string, points: number) -> ()
export type OnClientMarkerHitHandler = (rider: Element, forward: boolean) -> ()
export type OnClientMenuOpenHandler = (page: string) -> ()
export type OnClientMenuCloseHandler = () -> ()
export type OnClientMenuRowInputHandler = (page: string, row: string, dx: number, dy: number, kind: "drag" | "stick") -> ()
export type OnClientStateChangeHandler = (state: "boot" | "main_menu" | "menu" | "loading" | "ride" | "paused" | "results", old: "boot" | "main_menu" | "menu" | "loading" | "ride" | "paused" | "results") -> ()
export type OnClientSongEndHandler = (id: string) -> ()
export type OnClientSettingChangeHandler = (name: string, value: NetValue) -> ()
export type OnClientCareerResultHandler = (id: number, ok: boolean, value: number?, reason: string?) -> ()
export type OnClientMovieCallHandler = (movie: string, name: string, ...NetValue) -> ()
export type OnClientMovieResultHandler = (id: number, ok: boolean, value: NetValue, reason: string?) -> ()
export type OnClientAnchorChangeHandler = (movie: string, path: string, anchor: ScreenAnchor?, reason: string?) -> ()
export type OnClientActionHandler = (action: string, down: boolean) -> ()

declare extern type Image with
    function setPixels(self, pixels: any): boolean
    function publish(self, name: string): string
end

declare extern type View with
    function set(self, options: ViewOptions): boolean
    function close(self): boolean
    function image(self): string
    function state(self): ("loading" | "shown" | "failed" | "closed", string?)
end

declare root: Element
declare resourceRoot: Element
declare source: Element
declare this: Element
declare eventName: string
declare localPlayer: Element?
declare exports: ((name: string, fn: (...any) -> ...any) -> ()) & { [string]: { [string]: (self: any, ...any) -> ...any } }

declare function getResourceName(): string
declare function setTimer(callback: (...any) -> ...any, interval: number, times: number, ...: any): Timer
declare function killTimer(timer: Timer): boolean
declare function isTimer(value: any): boolean
declare function addCommandHandler(name: string, handler: (...any) -> ...any): boolean
declare function removeCommandHandler(name: string, handler: ((...any) -> ...any)?): boolean
declare function get(name: string): NetValue
declare function createElement(type: string, id: string?): Element
declare function destroyElement(element: Element): boolean
declare function isElement(value: any): boolean
declare function getElementType(element: Element): string
declare function getElementID(element: Element): string
declare function setElementID(element: Element, id: string): boolean
declare function getElementByID(id: string, index: number?): Element?
declare function getElementParent(element: Element): Element?
declare function setElementParent(element: Element, parent: Element): boolean
declare function getElementChildren(element: Element, type: string?): { Element }
declare function getElementsByType(type: string, startAt: Element?): { Element }
declare function getRootElement(): Element
declare function getResourceRootElement(): Element
declare function setElementData(element: Element, key: string, value: NetValue, sync: ("local" | "subscribers" | "broadcast")?): boolean
declare function getElementData(element: Element, key: string): NetValue
declare function hasElementData(element: Element, key: string): boolean
declare function removeElementData(element: Element, key: string): boolean
declare function addEvent(name: string, remote: boolean?): boolean
declare addEventHandler: ((name: "onClientResourceStart", element: Element, handler: OnClientResourceStartHandler, propagate: boolean?) -> boolean) & ((name: "onClientResourceStop", element: Element, handler: OnClientResourceStopHandler, propagate: boolean?) -> boolean) & ((name: "onClientElementDataChange", element: Element, handler: OnClientElementDataChangeHandler, propagate: boolean?) -> boolean) & ((name: "onClientRender", element: Element, handler: OnClientRenderHandler, propagate: boolean?) -> boolean) & ((name: "onClientKey", element: Element, handler: OnClientKeyHandler, propagate: boolean?) -> boolean) & ((name: "onClientRiderLand", element: Element, handler: OnClientRiderLandHandler, propagate: boolean?) -> boolean) & ((name: "onClientTrick", element: Element, handler: OnClientTrickHandler, propagate: boolean?) -> boolean) & ((name: "onClientMarkerHit", element: Element, handler: OnClientMarkerHitHandler, propagate: boolean?) -> boolean) & ((name: "onClientMenuOpen", element: Element, handler: OnClientMenuOpenHandler, propagate: boolean?) -> boolean) & ((name: "onClientMenuClose", element: Element, handler: OnClientMenuCloseHandler, propagate: boolean?) -> boolean) & ((name: "onClientMenuRowInput", element: Element, handler: OnClientMenuRowInputHandler, propagate: boolean?) -> boolean) & ((name: "onClientStateChange", element: Element, handler: OnClientStateChangeHandler, propagate: boolean?) -> boolean) & ((name: "onClientSongEnd", element: Element, handler: OnClientSongEndHandler, propagate: boolean?) -> boolean) & ((name: "onClientSettingChange", element: Element, handler: OnClientSettingChangeHandler, propagate: boolean?) -> boolean) & ((name: "onClientCareerResult", element: Element, handler: OnClientCareerResultHandler, propagate: boolean?) -> boolean) & ((name: "onClientMovieCall", element: Element, handler: OnClientMovieCallHandler, propagate: boolean?) -> boolean) & ((name: "onClientMovieResult", element: Element, handler: OnClientMovieResultHandler, propagate: boolean?) -> boolean) & ((name: "onClientAnchorChange", element: Element, handler: OnClientAnchorChangeHandler, propagate: boolean?) -> boolean) & ((name: "onClientAction", element: Element, handler: OnClientActionHandler, propagate: boolean?) -> boolean) & ((name: string, element: Element, handler: (...any) -> ...any, propagate: boolean?) -> boolean)
declare function removeEventHandler(name: string, element: Element, handler: (...any) -> ...any): boolean
declare function triggerEvent(name: string, source: Element, ...: NetValue): boolean
declare function cancelEvent(): boolean
declare function wasEventCancelled(): boolean
declare function triggerServerEvent(name: string, source: Element, ...: NetValue): boolean
declare function triggerLatentServerEvent(name: string, bandwidth: number, source: Element, ...: NetValue): LatentHandle
declare function getLatentEventStatus(handle: LatentHandle): LatentStatus?
declare function cancelLatentEvent(handle: LatentHandle): boolean
declare function getLatentEventHandles(): { LatentHandle }
declare function getLocalRider(): Element?
declare function getRiders(): { Element }
declare function getRiderState(rider: Element): RiderState?
declare function getInstance(): Instance?
declare function getStandings(): { Standing }
declare function getContent(id: string): ContentInfo?
declare function listContent(kind: "texture" | "model" | "object" | "material" | "character" | "gear" | "board" | "anim" | "track" | "drop" | "event" | "lighting" | "sky" | "postfx" | "particles" | "sound" | "music" | "movie" | "ui" | "font" | "string" | "tuning" | "scoring" | "script" | "marker" | "map" | "gamemode" | "trick" | "store" | "peak" | "range" | "ghost"): { string }
declare function preloadContent(id: string): boolean
declare function getGroundHeight(x: number, z: number): number?
declare function createMarker(id: string, position: Vec3, options: MarkerOptions?): Element
declare function setMarkerPosition(marker: Element, position: Vec3): boolean
declare function getMarkerPosition(marker: Element): Vec3
declare function setMarkerColor(marker: Element, color: number): boolean
declare function setMarkerVisible(marker: Element, visible: boolean): boolean
declare function bindKey(key: BindableKey, state: "down" | "up" | "both", handler: (...any) -> ...any): boolean
declare function unbindKey(key: BindableKey, state: ("down" | "up" | "both")?, handler: ((...any) -> ...any)?): boolean
declare function setCameraTarget(rider: Element?): boolean
declare function fadeCamera(fadeIn: boolean, seconds: number?, color: number?): boolean
declare function playSound(id: string, position: Vec3?): boolean
declare function playMusic(id: string): boolean
declare function showHudMessage(title: string, text: string, seconds: number?): boolean
declare function tocolor(r: number, g: number, b: number, a: number?): number
declare function getScreen(): Screen?
declare function getCursor(): Point?
declare function captureMenuKeys(on: boolean): boolean

declare career: {
    getProfile: () -> Profile?,
}

declare content: {
    override: (id: string, source: string) -> boolean,
    clearOverride: (id: string) -> boolean,
    setMoviePaused: (id: string, paused: boolean) -> boolean,
}

declare draw: {
    text: (text: string, x: number, y: number, color: number?, options: TextOptions?) -> boolean,
    rect: (x: number, y: number, w: number, h: number, color: number) -> boolean,
    image: (x: number, y: number, w: number, h: number, texture: string, color: number?) -> boolean,
}

declare game: {
    getState: () -> GameState,
}

declare image: {
    new: (width: number, height: number) -> Image,
    renderModel: (options: RenderOptions) -> string,
    state: (id: string) -> ("loading" | "shown" | "ready" | "failed" | "closed" | "none", string?),
    remove: (id: string) -> boolean,
}

declare input: {
    isDown: (action: string) -> boolean,
    getBinding: (action: string) -> ActionBinding,
}

declare json: {
    encode: (value: NetValue) -> string,
    decode: (text: string) -> NetValue,
}

declare look: {
    set: (slot: "head" | "hair" | "eyes" | "headgear" | "jackets" | "pants" | "gloves" | "boots" | "goggles" | "headlamp" | "protection" | "thermal" | "oxygentank" | "iceaxe" | "wingsuit" | "snowboard", look: NetValue) -> (boolean, string?),
    clear: (slot: "head" | "hair" | "eyes" | "headgear" | "jackets" | "pants" | "gloves" | "boots" | "goggles" | "headlamp" | "protection" | "thermal" | "oxygentank" | "iceaxe" | "wingsuit" | "snowboard") -> (boolean, string?),
    get: (slot: "head" | "hair" | "eyes" | "headgear" | "jackets" | "pants" | "gloves" | "boots" | "goggles" | "headlamp" | "protection" | "thermal" | "oxygentank" | "iceaxe" | "wingsuit" | "snowboard") -> NetValue,
}

declare music: {
    play: (id: string, options: MusicOptions?) -> boolean,
    pause: () -> boolean,
    resume: () -> boolean,
    stop: (fade: number?) -> boolean,
    seek: (seconds: number) -> boolean,
    setVolume: (volume: number) -> boolean,
    getState: () -> MusicState?,
}

declare screen: {
    anchor: (movie: string, path: string) -> (ScreenAnchor?, string?),
    forget: (movie: string, path: string) -> boolean,
    place: (movie: string, path: string, draw: (...any) -> ...any) -> (number?, string?),
    unplace: (id: number) -> boolean,
    call: (movie: string, name: string, ...NetValue) -> (number?, string?),
}

declare storage: {
    get: (key: string) -> NetValue,
    set: (key: string, value: NetValue) -> (),
    getProfile: (key: string) -> NetValue,
    setProfile: (key: string, value: NetValue) -> (),
}

declare ui: {
    menu: (spec: any) -> boolean,
    open: (page: string?) -> boolean,
    close: () -> boolean,
    refresh: () -> boolean,
    getPad: () -> PadState,
    getGlobe: () -> ("world" | "range" | "peak" | "drop")?,
}

declare view: {
    new: (options: ViewOptions) -> View,
}
