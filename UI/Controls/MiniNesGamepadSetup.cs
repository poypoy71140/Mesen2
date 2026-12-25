using Mesen.Config;
using Mesen.Interop;
using Mesen.Utilities;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;

namespace Mesen.Controls
{
	public enum GamepadSetupStep
	{
		Up,
		Down,
		Left,
		Right,
		A,
		B,
		Select,
		Start,
		X,
		Y,
		L,
		R,
		Home,
		Done
	}

	/// <summary>
	/// Configures any gamepad by asking the user to press each button, one after the other.
	/// This works with all gamepads, because it does not rely on the position/number of the buttons.
	/// </summary>
	public class MiniNesGamepadSetup
	{
		private const UInt16 FirstGamepadKey = 0x1000;
		private static int _detectingGamepads = 0;

		private readonly Dictionary<GamepadSetupStep, UInt16> _buttons = new();
		private HashSet<UInt16> _previousKeys;
		private UInt16 _waitForRelease = 0;
		private int? _device;

		public GamepadSetupStep Step { get; private set; } = GamepadSetupStep.Up;
		public int Player { get; set; }
		public string Error { get; private set; } = "";
		public bool IsCancelled { get; private set; }

		//Some gamepads don't have these buttons
		public bool CanSkip => Step is >= GamepadSetupStep.Select and < GamepadSetupStep.Done;

		/// <summary>True when the gamepad has the X/Y/L/R buttons (e.g: SNES gamepads)</summary>
		public bool HasExtraButtons => _buttons.ContainsKey(GamepadSetupStep.X);

		public MiniNesGamepadSetup(int player)
		{
			Player = player;
			_previousKeys = new(InputApi.GetPressedKeys());
			DetectGamepads();
		}

		public static bool IsGamepadKey(UInt16 key) => key >= FirstGamepadKey;

		/// <summary>Returns a value that identifies the gamepad (each gamepad uses a separate range of 256 keys)</summary>
		public static int GetDevice(UInt16 key) => key >> 8;

		/// <summary>Looks for gamepads that were connected (or turned back on) after the application was started</summary>
		public static void DetectGamepads()
		{
			if(Interlocked.Exchange(ref _detectingGamepads, 1) == 0) {
				//This can be slow, don't block the UI
				Task.Run(() => {
					try {
						InputApi.UpdateInputDevices();
					} finally {
						Interlocked.Exchange(ref _detectingGamepads, 0);
					}
				});
			}
		}

		/// <summary>Returns the player that uses this gamepad (1 or 2), or 0 if it is not configured yet</summary>
		public static int GetPlayer(int device)
		{
			NesConfig cfg = ConfigManager.Config.Nes;
			return UsesDevice(cfg.Port1, device) ? 1 : (UsesDevice(cfg.Port2, device) ? 2 : 0);
		}

		/// <summary>Ignores sticks and triggers, which can be active when nothing is pressed on some devices</summary>
		public static bool IsButton(UInt16 key)
		{
			string name = InputApi.GetKeyName(key);
			return name.StartsWith("Joy") ? name.Contains(" But") || name.Contains(" DPad") : !name.Contains("RT ") && !name.Contains("LT ");
		}

		/// <summary>Processes the buttons that were pressed since the last call, returns true if something changed</summary>
		public bool Update()
		{
			HashSet<UInt16> keys = new(InputApi.GetPressedKeys());
			List<UInt16> newKeys = keys.Where(k => !_previousKeys.Contains(k)).ToList();
			_previousKeys = keys;

			if(newKeys.Contains(InputApi.GetKeyCode("Esc"))) {
				IsCancelled = true;
				return true;
			} else if(newKeys.Contains(InputApi.GetKeyCode("Space"))) {
				Skip();
				return true;
			} else if(newKeys.Contains(InputApi.GetKeyCode("Left Arrow"))) {
				Player = 1;
				return true;
			} else if(newKeys.Contains(InputApi.GetKeyCode("Right Arrow"))) {
				Player = 2;
				return true;
			}

			if(_waitForRelease != 0) {
				//Some gamepads send more than one key for a button, ignore everything until it is released
				if(keys.Contains(_waitForRelease)) {
					return false;
				}
				_waitForRelease = 0;
			}

			UInt16 key = newKeys.Find(k => IsGamepadKey(k) && (_device == null || GetDevice(k) == _device));
			if(key == 0) {
				return false;
			}

			_waitForRelease = key;
			_device = GetDevice(key);

			if(_buttons.ContainsValue(key)) {
				if(CanSkip) {
					Skip();
				} else {
					Error = MiniNesText.GamepadAlreadyUsed;
				}
				return true;
			}

			_buttons[Step] = key;
			NextStep();
			return true;
		}

		public void Skip()
		{
			if(Step == GamepadSetupStep.X) {
				//NES gamepads don't have any of these buttons
				Error = "";
				Step = GamepadSetupStep.Home;
			} else if(CanSkip) {
				NextStep();
			}
		}

		private void NextStep()
		{
			Error = "";
			Step++;
		}

		private static KeyMapping[] GetMappings(ControllerConfig cfg)
		{
			return new KeyMapping[] { cfg.Mapping1, cfg.Mapping2, cfg.Mapping3, cfg.Mapping4 };
		}

		private static IEnumerable<UInt16> GetKeys(KeyMapping m)
		{
			return new UInt16[] { m.Up, m.Down, m.Left, m.Right, m.A, m.B, m.X, m.Y, m.L, m.R, m.Select, m.Start }.Where(k => k != 0);
		}

		private static bool UsesDevice(KeyMapping mapping, int device)
		{
			return GetKeys(mapping).Any(k => IsGamepadKey(k) && GetDevice(k) == device);
		}

		private static bool UsesDevice(ControllerConfig cfg, int device)
		{
			return GetMappings(cfg).Any(m => UsesDevice(m, device));
		}

		/// <summary>Saves the buttons, without changing the keyboard and the other gamepads</summary>
		public void Save()
		{
			if(_device is not int device) {
				return;
			}

			Configuration cfg = ConfigManager.Config;
			SetMapping(device, ControllerType.NesController, cfg.Nes.Port1, cfg.Nes.Port2);
			SetMapping(device, ControllerType.SnesController, cfg.Snes.Port1, cfg.Snes.Port2);
			SetMapping(device, ControllerType.GameboyController, cfg.Gameboy.Controller, null);
			SetMapping(device, ControllerType.GbaController, cfg.Gba.Controller, null);

			List<UInt16> homeButtons = cfg.Preferences.MiniNesHomeButtons;
			homeButtons.RemoveAll(k => GetDevice(k) == device);
			if(_buttons.TryGetValue(GamepadSetupStep.Home, out UInt16 home)) {
				homeButtons.Add(home);
			}

			cfg.Nes.ApplyConfig();
			cfg.Snes.ApplyConfig();
			cfg.Gameboy.ApplyConfig();
			cfg.Gba.ApplyConfig();
			cfg.Preferences.ApplyConfig();
			cfg.Save();
		}

		private void SetMapping(int device, ControllerType type, ControllerConfig port1, ControllerConfig? port2)
		{
			foreach(KeyMapping mapping in GetMappings(port1).Concat(port2 != null ? GetMappings(port2) : Array.Empty<KeyMapping>())) {
				if(UsesDevice(mapping, device)) {
					mapping.ClearKeys(type);
				}
			}

			ControllerConfig? port = Player == 1 ? port1 : port2;
			if(port == null) {
				return;
			}

			if(port.Type == ControllerType.None) {
				port.Type = type;
			}

			KeyMapping[] mappings = GetMappings(port);
			KeyMapping target = mappings.FirstOrDefault(m => !GetKeys(m).Any())
				?? mappings.FirstOrDefault(m => GetKeys(m).All(IsGamepadKey))
				?? mappings[^1];

			target.ClearKeys(type);
			target.Up = GetButton(GamepadSetupStep.Up);
			target.Down = GetButton(GamepadSetupStep.Down);
			target.Left = GetButton(GamepadSetupStep.Left);
			target.Right = GetButton(GamepadSetupStep.Right);
			target.A = GetButton(GamepadSetupStep.A);
			target.B = GetButton(GamepadSetupStep.B);
			target.Select = GetButton(GamepadSetupStep.Select);
			target.Start = GetButton(GamepadSetupStep.Start);
			if(type is ControllerType.SnesController) {
				target.X = GetButton(GamepadSetupStep.X);
				target.Y = GetButton(GamepadSetupStep.Y);
			}
			if(type is ControllerType.SnesController or ControllerType.GbaController) {
				target.L = GetButton(GamepadSetupStep.L);
				target.R = GetButton(GamepadSetupStep.R);
			}
		}

		private UInt16 GetButton(GamepadSetupStep step)
		{
			return _buttons.TryGetValue(step, out UInt16 key) ? key : (UInt16)0;
		}
	}
}
