<?php

namespace OPNsense\VC100\Api;

use OPNsense\Base\ApiMutableModelControllerBase;

class SettingsController extends ApiMutableModelControllerBase
{
    protected static $internalModelName = 'vc100';
    protected static $internalModelClass = '\OPNsense\VC100\VC100';
}