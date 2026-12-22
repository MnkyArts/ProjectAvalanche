declare extern type Element with
end

declare extern type Timer with
end

declare extern type LatentHandle with
end

export type NetValue = nil | boolean | number | string | Element | { [any]: any }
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
export type NewInstance = { mode: ("freeride" | "race" | "trick" | "survive" | "death")?, capacity: number?, gamemode: string? }
export type Weather = { precipitation: number?, windSpeed: number?, windDirection: Vec3? }
export type GameState = { state: "boot" | "main_menu" | "menu" | "loading" | "ride" | "paused" | "results", view: string?, session: boolean, event: string? }
export type Screen = { width: number, height: number, stageX: number, stageY: number, stageWidth: number, stageHeight: number }
export type Point = { x: number, y: number }
export type RiderProfile = { id: string, name: string, xp: number, level: number }
export type Profile = { credits: number, riders: { RiderProfile }, items: { string } }
export type MusicOptions = { from: number?, fade: number? }
export type MusicState = { id: string, position: number, length: number, playing: boolean, volume: number, held: boolean }
export type TextOptions = { size: number?, align: ("left" | "center" | "right")?, shadow: boolean?, clipX: number?, clipW: number? }
export type PadState = { input: "keyboard" | "pad", kind: "none" | "xbox" | "playstation" | "nintendo" | "other", icons: "xbox" | "playstation", sticks: PadSticks?, triggers: PadTriggers? }
export type PadSticks = { left: StickAxes, right: StickAxes }
export type StickAxes = { x: number, y: number }
export type PadTriggers = { left: number, right: number }
export type UiProviderHandlers = { action: ((...any) -> ...any)?, activate: ((...any) -> ...any)?, deactivate: ((...any) -> ...any)? }
export type UserFile = { id: string, name: string, bytes: number, title: string?, artist: string? }
export type PickOptions = { kind: "image" | "audio" | "movie", also: ("image" | "audio" | "movie")?, title: string? }
export type ViewCamera = { yaw: number?, pitch: number?, distance: number?, target: Vec3? }
export type ViewOptions = { rider: string?, suit: string?, board: string?, gear: NetValue?, item: string?, model: string?, material: string?, object: string?, anim: string?, hold: number?, lighting: string?, camera: ViewCamera? }
export type RenderOptions = { name: string, width: number, height: number, rider: string?, suit: string?, board: string?, gear: NetValue?, item: string?, model: string?, material: string?, object: string?, anim: string?, hold: number?, lighting: string?, camera: ViewCamera? }
export type ScreenRect = { x: number, y: number, width: number, height: number }
export type ScreenAnchor = { stage: ScreenRect, window: ScreenRect?, visible: boolean, alpha: number, kind: "clip" | "list" | "grid" | "text" | "shape" | "bitmap", transition: "entering" | "shown" | "leaving", item: number?, cell: ScreenRect? }
export type ScreenOpenOptions = { back: string?, message: string? }
export type ScreenPlaceOptions = { input: boolean? }
export type ItemSpec = { name: string, base: string, title: string, rarity: number, level: number?, stats: NetValue?, rider: string?, textures: NetValue?, look: NetValue? }
export type ItemUpdate = { id: string, title: string?, textures: NetValue?, look: NetValue? }
export type ItemTexture = { material: string, param: "diffuseTexture" | "normalTexture" | "specularTexture" | "ambOcclusionTexture", image: string }
export type ItemStat = { stat: number, value: number }
export type RestockRequest = { kind: number, rarity: number?, level: number?, slot: number?, rider: string?, base: string?, stats: NetValue? }
export type ItemInfo = { id: string, title: string, base: string, kind: number, slot: number, level: number, rarity: number, cost: number, stats: { ItemStat }, rider: string?, owned: boolean, equipped: boolean, offered: boolean }
export type ActionBinding = { key: string?, keyName: string?, pad: string?, padName: string? }
export type EquipmentState = { step: "rider" | "gear" | "inventory" | "ready" | "advance" | "inventory_ready" | "movies" | "hint", rider: string?, kind: number?, slot: number, items: { string }, store: { string }, inventory: { string }, focus: EquipmentFocus?, event: EquipmentEvent? }
export type EquipmentFocus = { list: "items" | "store" | "inventory", index: number, id: string }
export type EquipmentEvent = { id: string, drop: string, mode: string }
export type Loadout = { rider: string, worn: { WornItem } }
export type WornItem = { kind: number, slot: number, id: string }
export type ItemRecord = { id: string, title: string, kind: number, slot: number, level: number, rarity: number, cost: number, stats: { ItemStat }, rider: string?, owned: boolean, equipped: boolean, offered: boolean }
export type PlaceEffect = { particles: string?, effect: string?, at: Vec3?, rider: Element?, joint: string?, object: string?, near: Vec3?, position: Vec3?, rotation: Vec3?, scale: number?, start: boolean? }
export type PlaceLight = { kind: ("point" | "spot" | "box")?, at: Vec3?, rider: Element?, joint: string?, object: string?, near: Vec3?, position: Vec3?, rotation: Vec3?, colour: number?, diffuse: number?, specular: number?, specularOn: boolean?, inner: number?, outer: number?, falloff: number?, cone: number?, penumbra: number?, dropoff: number?, width: number?, height: number?, projection: string?, start: boolean? }
export type PlaceModel = { at: Vec3?, object: string?, rotation: Vec3?, size: Vec3?, ao: number?, start: boolean? }
export type PlaceLook = { object: string?, near: Vec3?, radius: number?, ao: number?, visible: boolean? }
export type PlaceChange = { particles: string?, effect: string?, kind: ("point" | "spot" | "box")?, at: Vec3?, rider: Element?, joint: string?, object: string?, near: Vec3?, position: Vec3?, rotation: Vec3?, scale: number?, size: Vec3?, colour: number?, diffuse: number?, specular: number?, specularOn: boolean?, inner: number?, outer: number?, falloff: number?, cone: number?, penumbra: number?, dropoff: number?, width: number?, height: number?, projection: string?, radius: number?, ao: number?, visible: boolean?, start: boolean? }
export type MoviePlay = { movie: string?, screen: string?, anchor: string?, loop: boolean?, paused: boolean? }
export type OnResourceStartHandler = () -> ()
export type OnResourceStopHandler = () -> ()
export type OnElementDataChangeHandler = (key: string, old: NetValue, new: NetValue) -> ()
export type OnPlayerConnectingHandler = (name: string, keyId: string, join: number) -> ()
export type OnPlayerJoinHandler = () -> ()
export type OnPlayerQuitHandler = (reason: string) -> ()
export type OnRiderCheckpointHandler = (checkpoint: Element?, index: number, clock: number) -> ()
export type OnRiderFinishHandler = (clock: number, points: number, failed: boolean) -> ()
export type OnRoundStartHandler = (round: number, drop: string) -> ()
export type OnRoundEndHandler = (round: number) -> ()
export type OnMarkerHitHandler = (rider: Element, forward: boolean) -> ()
export type OnPlayerTriggerInvalidEventHandler = (eventName: string, isAdded: boolean, isRemote: boolean, package: string) -> ()
export type OnPlayerEventFloodHandler = (dropped: number) -> ()
export type OnResourcePreStartHandler = (resource: string) -> ()
export type OnResourceStateChangeHandler = (resource: string, old: "loaded" | "starting" | "running" | "stopping" | "stopped", new: "loaded" | "starting" | "running" | "stopping" | "stopped") -> ()
export type OnPlayerResourceStartHandler = (resource: string) -> ()
export type OnShutdownHandler = (roundEndSecs: number) -> ()
export type OnWorldOrderHandler = (call: "spawnRider" | "respawnRider" | "freezeRider" | "setRiderCharacter" | "startCountdown" | "createInstance" | "setPlayerInstance" | "setLighting" | "setSky" | "setWeather" | "setPostFx" | "createProp" | "moveProp" | "removeProp", player: Element?, instance: Element?, done: boolean, reason: string?, prop: Element?) -> ()

declare root: Element
declare resourceRoot: Element
declare source: Element
declare this: Element
declare eventName: string
declare client: Element?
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
declare function setElementOwner(element: Element, player: Element?): boolean
declare function getElementOwner(element: Element): Element?
declare function setElementData(element: Element, key: string, value: NetValue, sync: ("local" | "subscribers" | "broadcast")?): boolean
declare function getElementData(element: Element, key: string): NetValue
declare function hasElementData(element: Element, key: string): boolean
declare function removeElementData(element: Element, key: string): boolean
declare function setElementDataClientWritable(element: Element, key: string, writable: boolean): boolean
declare function addElementDataSubscriber(element: Element, key: string, player: Element): boolean
declare function removeElementDataSubscriber(element: Element, key: string, player: Element): boolean
declare function addEvent(name: string, remote: boolean?): boolean
declare addEventHandler: ((name: "onResourceStart", element: Element, handler: OnResourceStartHandler, propagate: boolean?) -> boolean) & ((name: "onResourceStop", element: Element, handler: OnResourceStopHandler, propagate: boolean?) -> boolean) & ((name: "onElementDataChange", element: Element, handler: OnElementDataChangeHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerConnecting", element: Element, handler: OnPlayerConnectingHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerJoin", element: Element, handler: OnPlayerJoinHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerQuit", element: Element, handler: OnPlayerQuitHandler, propagate: boolean?) -> boolean) & ((name: "onRiderCheckpoint", element: Element, handler: OnRiderCheckpointHandler, propagate: boolean?) -> boolean) & ((name: "onRiderFinish", element: Element, handler: OnRiderFinishHandler, propagate: boolean?) -> boolean) & ((name: "onRoundStart", element: Element, handler: OnRoundStartHandler, propagate: boolean?) -> boolean) & ((name: "onRoundEnd", element: Element, handler: OnRoundEndHandler, propagate: boolean?) -> boolean) & ((name: "onMarkerHit", element: Element, handler: OnMarkerHitHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerTriggerInvalidEvent", element: Element, handler: OnPlayerTriggerInvalidEventHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerEventFlood", element: Element, handler: OnPlayerEventFloodHandler, propagate: boolean?) -> boolean) & ((name: "onResourcePreStart", element: Element, handler: OnResourcePreStartHandler, propagate: boolean?) -> boolean) & ((name: "onResourceStateChange", element: Element, handler: OnResourceStateChangeHandler, propagate: boolean?) -> boolean) & ((name: "onPlayerResourceStart", element: Element, handler: OnPlayerResourceStartHandler, propagate: boolean?) -> boolean) & ((name: "onShutdown", element: Element, handler: OnShutdownHandler, propagate: boolean?) -> boolean) & ((name: "onWorldOrder", element: Element, handler: OnWorldOrderHandler, propagate: boolean?) -> boolean) & ((name: string, element: Element, handler: (...any) -> ...any, propagate: boolean?) -> boolean)
declare function removeEventHandler(name: string, element: Element, handler: (...any) -> ...any): boolean
declare function triggerEvent(name: string, source: Element, ...: NetValue): boolean
declare function cancelEvent(): boolean
declare function wasEventCancelled(): boolean
declare function triggerClientEvent(sendTo: Element | { Element }, name: string, source: Element, ...: NetValue): boolean
declare function triggerLatentClientEvent(sendTo: Element | { Element }, name: string, bandwidth: number, source: Element, ...: NetValue): LatentHandle
declare function getLatentEventStatus(handle: LatentHandle): LatentStatus?
declare function cancelLatentEvent(handle: LatentHandle): boolean
declare function getLatentEventHandles(): { LatentHandle }
declare function getPlayers(): { Element }
declare function getPlayerName(player: Element): string?
declare function getPlayerRider(player: Element): Element?
declare function getRiderPlayer(rider: Element): Element?
declare function getPlayerInstance(player: Element): Element?
declare function getInstances(): { Element }
declare function getInstance(instance: Element): InstanceInfo?
declare function getStandings(instance: Element): { ServerStanding }
declare function getRiders(instance: Element?): { Element }
declare function getRiderState(rider: Element): ServerRiderState?
declare function endRound(instance: Element, reason: string?): boolean
declare function createMarker(id: string, position: Vec3, options: ServerMarkerOptions?): Element
declare function createCheckpoint(id: string, position: Vec3, index: number, options: ServerMarkerOptions?): Element
declare function createTrigger(position: Vec3, radius: number, instance: Element?): Element
declare function setMarkerPosition(marker: Element, position: Vec3): boolean
declare function getMarkerPosition(marker: Element): Vec3
declare function setMarkerColor(marker: Element, color: number): boolean
declare function setMarkerVisible(marker: Element, visible: boolean): boolean
declare function playSoundFor(to: Element | { Element }, id: string, position: Vec3?): boolean
declare function showNotice(to: Element | { Element }, title: string, text: string, seconds: number?): boolean
declare function deferJoin(join: number): boolean
declare function acceptJoin(join: number): boolean
declare function refuseJoin(join: number, reason: string): boolean
declare function updateJoin(join: number, text: string): boolean
declare function kickPlayer(player: Element, reason: string?): (boolean, string?)
declare function banPlayer(player: Element, seconds: number?, reason: string?): (boolean, string?)
declare function mutePlayer(player: Element, seconds: number?, reason: string?): (boolean, string?)
declare function startResource(name: string): (boolean, string?)
declare function stopResource(name: string): (boolean, string?)
declare function restartResource(name: string): (boolean, string?)
declare function executeCommand(line: string): (boolean, string?)
declare function hasObjectPermissionTo(object: Element, right: string): boolean

declare json: {
    encode: (value: NetValue) -> string,
    decode: (text: string) -> NetValue,
}

declare storage: {
    get: (key: string) -> NetValue,
    set: (key: string, value: NetValue) -> (),
}
