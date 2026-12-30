# Package managers

`windows/manifests.ps1 -Version X.Y.Z` writes the manifests of a published release. Publishing a release runs it, and keeps the winget and Chocolatey files with the run as `packages`.

## Scoop

Nothing to send. `bucket/medium.json` on `main` is the package, and the release workflow updates it.

```powershell
scoop bucket add medium https://github.com/JoshiMinh/Medium
scoop install medium/medium
```

## winget

The package goes to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) as a pull request, and Microsoft asks you to accept its contributor agreement on the first one.

```powershell
winget install wingetcreate
winget validate --manifest packaging/winget
wingetcreate submit packaging/winget
```

After it is accepted: `winget install StackBase.Medium`.

## Chocolatey

Make an account on [community.chocolatey.org](https://community.chocolatey.org), and take your API key from the account page. Then, with the `.nupkg` of the release:

```powershell
choco apikey add --source https://push.chocolatey.org/ --key YOUR_KEY
choco push medium.1.0.0.nupkg --source https://push.chocolatey.org/
```

A moderator reviews the package, which can take days or weeks. After that: `choco install medium`.

## Before the first submission

The identifiers `StackBase.Medium` and `medium`, set in `manifests.ps1`, stay for good. Settle the name first.

## Microsoft Store

The Store signs the package, so Windows shows no SmartScreen warning.

1. Register at [Partner Center](https://storedeveloper.microsoft.com). Choose a company account if StackBase is a registered company, otherwise an individual one.
2. Create the product as an MSIX app and reserve its name.
3. Run `windows/build.ps1`, then `windows/store.ps1` with the values of the "Product identity" page:

   ```powershell
   ./packaging/windows/store.ps1 -Name '...' -Publisher 'CN=...' -PublisherDisplayName '...' -DisplayName '...'
   ```

4. Upload `target/package/Medium-X.Y.Z.msix`. The privacy policy is https://joshiminh.github.io/Medium/docs/privacy/.
5. For `runFullTrust`, say that Medium is a desktop program that opens the files the user chooses.

The package has no thumbnails in Explorer, no "Quick preview" in its menus and no `medium` command in terminals. Each release is a new upload by hand.
