'use strict';
const { contextBridge, ipcRenderer } = require('electron');

const SEND_EVENTS = ['push:model', 'push:progress', 'push:refresh', 'push:external'];

contextBridge.exposeInMainWorld('api', {
  invoke: (channel, payload) => ipcRenderer.invoke(channel, payload),
  onModel: (cb) => ipcRenderer.on('push:model', (_e, data) => cb(data)),
  onProgress: (cb) => ipcRenderer.on('push:progress', (_e, data) => cb(data)),
  onRefresh: (cb) => ipcRenderer.on('push:refresh', (_e, data) => cb(data)),
  onExternal: (cb) => ipcRenderer.on('push:external', (_e, data) => cb(data)),
});
