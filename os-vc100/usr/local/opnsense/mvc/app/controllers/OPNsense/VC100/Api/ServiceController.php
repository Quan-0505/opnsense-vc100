<?php

namespace OPNsense\VC100\Api;

use OPNsense\Base\ApiMutableServiceControllerBase;

class ServiceController extends ApiMutableServiceControllerBase
{
    protected static $internalServiceClass = '\OPNsense\VC100\VC100';
    protected static $internalServiceTemplate = 'OPNsense/VC100';
    protected static $internalServiceEnabled = 'general.Enabled';
    protected static $internalServiceName = 'vc100';
}