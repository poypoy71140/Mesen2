using Mesen.Config;
using Mesen.Interop;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;

namespace Mesen.Controls
{
	public enum MiniNesButton
	{
		Up,
		Down,
		Left,
		Right,
		A,
		B,
		Select
	}

	/// <summary>Converts the pressed keys/gamepad buttons (based on player 1's mappings) to home screen actions</summary>
	public class MiniNesInput
	{
		private const int RepeatDelay = 400;
		private const int RepeatInterval = 110;

		private readonly HashSet<UInt16> _pressedKeys = new();
		private readonly Stopwatch _repeatTimer = new();
		private MiniNesButton? _heldButton;
		private long _nextRepeat;
		private bool _waitForRelease = true;

		//Gamepads that were already offered to the user, and gamepads used by player 1
		private readonly HashSet<int> _ignoredGamepads = new();
		private readonly HashSet<int> _activeGamepads = new();

		/// <summary>True when a button was pressed on a gamepad that is not configured yet</summary>
		public bool HasNewGamepad { get; private set; }

		/// <summary>Player that will most likely use the new gamepad</summary>
		public int NewGamepadPlayer => _activeGamepads.Count > 0 ? 2 : 1;

		public bool IsAnyKeyPressed => _pressedKeys.Count > 0;

		/// <summary>Ignores all input until every button is released</summary>
		public void Reset()
		{
			_waitForRelease = true;
			_heldButton = null;
		}

		public List<MiniNesButton> Update()
		{
			List<MiniNesButton> actions = new();
			List<UInt16> keys = InputApi.GetPressedKeys();
			HasNewGamepad = false;

			if(_waitForRelease) {
				_waitForRelease = keys.Count > 0;
				_pressedKeys.Clear();
				_pressedKeys.UnionWith(keys);
				return actions;
			}

			if(keys.Count > 0 && keys.Exists(k => !_pressedKeys.Contains(k))) {
				Dictionary<UInt16, MiniNesButton> mappings = GetMappings();
				foreach(UInt16 key in keys) {
					if(_pressedKeys.Contains(key)) {
						continue;
					}

					bool isMapped = mappings.TryGetValue(key, out MiniNesButton button);
					if(MiniNesGamepadSetup.IsGamepadKey(key)) {
						CheckGamepad(key, isMapped);
					}

					if(isMapped) {
						actions.Add(button);
						_heldButton = button is MiniNesButton.Left or MiniNesButton.Right ? button : null;
						_nextRepeat = RepeatDelay;
						_repeatTimer.Restart();
					}
				}
			} else if(!_pressedKeys.SetEquals(keys)) {
				//A button was released
				_heldButton = null;
			} else if(_heldButton != null && _repeatTimer.ElapsedMilliseconds >= _nextRepeat) {
				_nextRepeat += RepeatInterval;
				actions.Add(_heldButton.Value);
			}

			_pressedKeys.Clear();
			_pressedKeys.UnionWith(keys);
			return actions;
		}

		private void CheckGamepad(UInt16 key, bool isMapped)
		{
			int device = MiniNesGamepadSetup.GetDevice(key);
			int player = MiniNesGamepadSetup.GetPlayer(device);
			if(player == 1) {
				_activeGamepads.Add(device);
			} else if(player == 0 && !isMapped && MiniNesGamepadSetup.IsButton(key) && _ignoredGamepads.Add(device)) {
				HasNewGamepad = true;
			}
		}

		private static Dictionary<UInt16, MiniNesButton> GetMappings()
		{
			Dictionary<UInt16, MiniNesButton> result = new();

			void Add(UInt16 key, MiniNesButton button)
			{
				if(key != 0) {
					//Keep the first mapping when a key is used for different buttons, NES mappings have priority
					result.TryAdd(key, button);
				}
			}

			Configuration cfg = ConfigManager.Config;
			ControllerConfig[] controllers = {
				cfg.Nes.Port1, cfg.Snes.Port1, cfg.PcEngine.Port1, cfg.Gameboy.Controller,
				cfg.Gba.Controller, cfg.Sms.Port1, cfg.Ws.ControllerHorizontal
			};

			foreach(KeyMapping mapping in controllers.SelectMany(c => new KeyMapping[] { c.Mapping1, c.Mapping2, c.Mapping3, c.Mapping4 })) {
				Add(mapping.Up, MiniNesButton.Up);
				Add(mapping.Down, MiniNesButton.Down);
				Add(mapping.Left, MiniNesButton.Left);
				Add(mapping.Right, MiniNesButton.Right);
				Add(mapping.A, MiniNesButton.A);
				Add(mapping.Start, MiniNesButton.A);
				Add(mapping.B, MiniNesButton.B);
				Add(mapping.Select, MiniNesButton.Select);
			}

			//Standard keys, these always work unless they are mapped to something else
			Add(InputApi.GetKeyCode("Up Arrow"), MiniNesButton.Up);
			Add(InputApi.GetKeyCode("Down Arrow"), MiniNesButton.Down);
			Add(InputApi.GetKeyCode("Left Arrow"), MiniNesButton.Left);
			Add(InputApi.GetKeyCode("Right Arrow"), MiniNesButton.Right);
			Add(InputApi.GetKeyCode("Enter"), MiniNesButton.A);
			Add(InputApi.GetKeyCode("Esc"), MiniNesButton.B);
			Add(InputApi.GetKeyCode("Backspace"), MiniNesButton.B);
			Add(InputApi.GetKeyCode("Space"), MiniNesButton.Select);
			return result;
		}
	}
}
