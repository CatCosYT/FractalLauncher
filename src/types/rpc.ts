export interface RpcButton {
	label: string;
	url: string;
}

export interface RpcActivityPayload {
	details?: string;
	state?: string;
	startTimestamp?: number;
	largeImageKey?: string;
	largeImageText?: string;
	smallImageKey?: string;
	smallImageText?: string;
	buttons?: [RpcButton] | [RpcButton, RpcButton];
}